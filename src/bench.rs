//! Đo engine CSV trực tiếp, không qua MCP transport.
//!
//! Mục đích: tách overhead serialization/transport khỏi chi phí engine, để so
//! cân bằng với prototype Python + Polars (cũng đo engine trực tiếp).
//!
//! Chạy:
//!     file-tools bench --csv <path> --runs 10 --warmup 3 [--autosave]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use polars::prelude::*;
use polars_io::ipc::{IpcReader, IpcWriter};

use crate::features::csv::autosave::config::{AutoSaveConfig, AutoSaveMode, AutoSaveStrategy};
use crate::features::csv::engine::transformations as tf;
use crate::features::csv::service::CsvService;
use crate::features::csv::session::manager::SessionManager;
use crate::shared::file_io::write_coordinator::{self, Fingerprint, WriteCoordinator, WriteTiming};

const ARROW_CACHE_FORMAT_VERSION: u32 = 1;

/// Kết quả một ca đo.
#[derive(Debug, Clone)]
pub struct CaseTiming {
    pub case: &'static str,
    pub ms: f64,
    pub rows: usize,
    pub write_timing: Option<WriteTiming>,
    pub load_timing: Option<LoadBreakdown>,
}

#[derive(Debug, Clone)]
pub struct LoadBreakdown {
    pub csv_read_ms: f64,
    pub csv_parse_ms: f64,
    pub session_ms: f64,
    pub fingerprint_ms: f64,
    pub cache_hit: bool,
    pub cache_fingerprint_ms: f64,
    pub ipc_read_ms: f64,
    pub cache_write_ms: f64,
    pub cache_evicted_bytes: u64,
    pub cache_evicted_files: usize,
}

#[derive(Debug, Clone, Copy, Default)]
struct CachePruneStats {
    bytes: u64,
    files: usize,
}

#[derive(Debug)]
struct CacheEntry {
    path: PathBuf,
    bytes: u64,
    modified: std::time::SystemTime,
}

fn collect_cache_entries(dir: &Path, entries: &mut Vec<CacheEntry>) -> std::io::Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    for item in std::fs::read_dir(dir)? {
        let item = item?;
        let path = item.path();
        let kind = item.file_type()?;
        if kind.is_dir() {
            collect_cache_entries(&path, entries)?;
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "arrow") {
            let metadata = item.metadata()?;
            entries.push(CacheEntry {
                path,
                bytes: metadata.len(),
                modified: metadata.modified().unwrap_or(std::time::UNIX_EPOCH),
            });
        }
    }
    Ok(())
}

/// Keep the newest Arrow IPC entries within the configured byte budget.
fn prune_cache(cache_dir: &Path, max_bytes: u64) -> std::io::Result<CachePruneStats> {
    let mut entries = Vec::new();
    collect_cache_entries(cache_dir, &mut entries)?;
    let mut total_bytes = entries
        .iter()
        .fold(0u64, |total, entry| total.saturating_add(entry.bytes));
    if total_bytes <= max_bytes {
        return Ok(CachePruneStats::default());
    }
    entries.sort_by(|a, b| {
        a.modified
            .cmp(&b.modified)
            .then_with(|| a.path.cmp(&b.path))
    });
    let mut removed = CachePruneStats::default();
    for entry in entries {
        if total_bytes <= max_bytes {
            break;
        }
        match std::fs::remove_file(&entry.path) {
            Ok(()) => {
                total_bytes = total_bytes.saturating_sub(entry.bytes);
                removed.bytes = removed.bytes.saturating_add(entry.bytes);
                removed.files += 1;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    remove_empty_cache_dirs(cache_dir)?;
    Ok(removed)
}

fn remove_empty_cache_dirs(dir: &Path) -> std::io::Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    for item in std::fs::read_dir(dir)? {
        let item = item?;
        if item.file_type()?.is_dir() {
            let child = item.path();
            remove_empty_cache_dirs(&child)?;
            match std::fs::remove_dir(&child) {
                Ok(()) => {}
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::DirectoryNotEmpty | std::io::ErrorKind::NotFound
                    ) => {}
                Err(error) => return Err(error),
            }
        }
    }
    Ok(())
}

fn cache_size_bytes(cache_dir: &Path) -> std::io::Result<u64> {
    let mut entries = Vec::new();
    collect_cache_entries(cache_dir, &mut entries)?;
    Ok(entries
        .iter()
        .fold(0u64, |total, entry| total.saturating_add(entry.bytes)))
}

fn touch_cache_entry(path: &Path) {
    if let Ok(file) = std::fs::File::open(path) {
        let times = std::fs::FileTimes::new().set_modified(std::time::SystemTime::now());
        let _ = file.set_times(times);
    }
}

struct CachedRead {
    frame: DataFrame,
    fingerprint: Fingerprint,
    hit: bool,
    fingerprint_ms: f64,
    ipc_read_ms: f64,
    write_ms: f64,
    parse_ms: f64,
    evicted: CachePruneStats,
}

fn read_csv_cached(
    path: &Path,
    cache_dir: &Path,
    read_threads: Option<usize>,
    read_rechunk: bool,
    read_low_memory: bool,
    fixture_schema: bool,
    read_chunk_size: Option<usize>,
    cache_max_bytes: u64,
) -> Result<CachedRead, String> {
    use std::time::Instant;

    let t = Instant::now();
    let fingerprint = write_coordinator::fingerprint_path(path).map_err(|e| e.to_string())?;
    let fingerprint_ms = t.elapsed().as_secs_f64() * 1000.0;
    let Fingerprint::Blake3(content_hash) = &fingerprint else {
        return Err("không thể cache file nguồn không tồn tại".to_string());
    };
    let options = format!(
        "cache_format={ARROW_CACHE_FORMAT_VERSION};polars={};threads={read_threads:?};rechunk={read_rechunk};low_memory={read_low_memory};schema={fixture_schema};chunk={read_chunk_size:?}",
        polars::VERSION
    );
    let options_hash = blake3::hash(options.as_bytes()).to_hex().to_string();
    let cache_path = cache_dir
        .join(&content_hash[..2])
        .join(format!("{content_hash}-{options_hash}.arrow"));

    let read_started = Instant::now();
    if let Ok(file) = std::fs::File::open(&cache_path) {
        if let Ok(frame) = IpcReader::new(file).finish() {
            touch_cache_entry(&cache_path);
            return Ok(CachedRead {
                frame,
                fingerprint,
                hit: true,
                fingerprint_ms,
                ipc_read_ms: read_started.elapsed().as_secs_f64() * 1000.0,
                write_ms: 0.0,
                parse_ms: 0.0,
                evicted: CachePruneStats::default(),
            });
        }
    }
    let ipc_read_ms = read_started.elapsed().as_secs_f64() * 1000.0;
    let parse_started = Instant::now();
    let frame = read_csv(
        path,
        read_threads,
        read_rechunk,
        read_low_memory,
        fixture_schema,
        read_chunk_size,
    )?;
    let parse_ms = parse_started.elapsed().as_secs_f64() * 1000.0;
    let write_started = Instant::now();
    let (write_ms, evicted) = if cache_max_bytes == 0 {
        (0.0, CachePruneStats::default())
    } else {
        let write_result = (|| -> Result<(), String> {
            let parent = cache_path
                .parent()
                .ok_or_else(|| "cache path parent missing".to_string())?;
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            crate::shared::file_io::atomic_write::write_atomic(&cache_path, |file| {
                IpcWriter::new(file)
                    .finish(&mut frame.clone())
                    .map_err(|e| std::io::Error::other(e.to_string()))
            })
            .map_err(|e| e.to_string())?;
            Ok(())
        })();
        match write_result {
            Ok(()) => {
                let evicted = prune_cache(cache_dir, cache_max_bytes).map_err(|e| e.to_string())?;
                (write_started.elapsed().as_secs_f64() * 1000.0, evicted)
            }
            Err(_) => (0.0, CachePruneStats::default()),
        }
    };
    Ok(CachedRead {
        frame,
        fingerprint,
        hit: false,
        fingerprint_ms,
        ipc_read_ms,
        write_ms,
        parse_ms,
        evicted,
    })
}

/// Peak RSS của process hiện tại, tính bằng KB.
///
/// Trên macOS `ru_maxrss` tính bằng byte; trên Linux tính bằng KB.
fn peak_rss_kb() -> u64 {
    #[cfg(target_os = "macos")]
    {
        use std::mem::MaybeUninit;
        let mut usage = MaybeUninit::<libc::rusage>::uninit();
        // SAFETY: getrusage ghi vào con trỏ hợp lệ; RUSAGE_SELF luôn hợp lệ.
        let rc = unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) };
        if rc != 0 {
            return 0;
        }
        // SAFETY: rc == 0 nghĩa là getrusage đã khởi tạo đầy đủ.
        let usage = unsafe { usage.assume_init() };
        (usage.ru_maxrss as u64) / 1024
    }
    #[cfg(not(target_os = "macos"))]
    {
        use std::mem::MaybeUninit;
        let mut usage = MaybeUninit::<libc::rusage>::uninit();
        // SAFETY: như trên.
        let rc = unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) };
        if rc != 0 {
            return 0;
        }
        // SAFETY: như trên.
        let usage = unsafe { usage.assume_init() };
        usage.ru_maxrss as u64
    }
}

/// Đọc CSV từ đường dẫn.
fn read_csv(
    path: &std::path::Path,
    read_threads: Option<usize>,
    read_rechunk: bool,
    read_low_memory: bool,
    fixture_schema: bool,
    read_chunk_size: Option<usize>,
) -> Result<DataFrame, String> {
    CsvReadOptions::default()
        .with_n_threads(read_threads)
        .with_rechunk(read_rechunk)
        .with_low_memory(read_low_memory)
        .with_chunk_size(read_chunk_size.unwrap_or(1 << 18))
        .with_schema(fixture_schema.then(|| {
            Arc::new(Schema::from_iter([
                Field::new("id".into(), DataType::Int64),
                Field::new("name".into(), DataType::String),
                Field::new("category".into(), DataType::String),
                Field::new("amount".into(), DataType::Float64),
                Field::new("qty".into(), DataType::Int64),
                Field::new("constant".into(), DataType::Int64),
                Field::new("mixed".into(), DataType::String),
                Field::new("emoji".into(), DataType::String),
                Field::new("note".into(), DataType::String),
            ]))
        }))
        .try_into_reader_with_file_path(Some(path.to_path_buf()))
        .map_err(|e| e.to_string())?
        .finish()
        .map_err(|e| e.to_string())
}

/// Chạy một lượt đo đầy đủ.
async fn one_run(
    csv: &std::path::Path,
    work: &std::path::Path,
    autosave: bool,
    read_threads: Option<usize>,
    read_rechunk: bool,
    read_low_memory: bool,
    fixture_schema: bool,
    read_chunk_size: Option<usize>,
    cache_dir: Option<&Path>,
    cache_max_bytes: u64,
    load_only: bool,
) -> Result<Vec<CaseTiming>, String> {
    let coord = Arc::new(WriteCoordinator::new());
    let sessions = Arc::new(SessionManager::new(100, 60, 100, coord.clone()));
    let svc = CsvService::new(sessions.clone(), coord);

    let sid = sessions.create().await.map_err(|e| e.to_string())?;

    // load: tách read_csv và svc.load để thấy chi phí từng phần.
    let cached = if let Some(cache_dir) = cache_dir {
        Some(read_csv_cached(
            work,
            cache_dir,
            read_threads,
            read_rechunk,
            read_low_memory,
            fixture_schema,
            read_chunk_size,
            cache_max_bytes,
        )?)
    } else {
        None
    };
    let (
        df,
        known_fingerprint,
        read_ms,
        parse_ms,
        cache_hit,
        cache_fingerprint_ms,
        ipc_read_ms,
        cache_write_ms,
        cache_evicted_bytes,
        cache_evicted_files,
    ) = match cached {
        Some(c) => (
            c.frame,
            Some(c.fingerprint),
            c.parse_ms + c.fingerprint_ms + c.ipc_read_ms + c.write_ms,
            c.parse_ms,
            c.hit,
            c.fingerprint_ms,
            c.ipc_read_ms,
            c.write_ms,
            c.evicted.bytes,
            c.evicted.files,
        ),
        None => {
            let t = Instant::now();
            let df = read_csv(
                work,
                read_threads,
                read_rechunk,
                read_low_memory,
                fixture_schema,
                read_chunk_size,
            )?;
            let elapsed = t.elapsed().as_secs_f64() * 1000.0;
            (df, None, elapsed, elapsed, false, 0.0, 0.0, 0.0, 0, 0)
        }
    };

    let t = Instant::now();
    let (loaded, service_load_timing) = svc
        .load_with_timing_and_fingerprint(&sid, df, Some(work.to_path_buf()), known_fingerprint)
        .await
        .map_err(|e| e.to_string())?;
    let commit_ms = t.elapsed().as_secs_f64() * 1000.0;
    let load_ms = read_ms + commit_ms;
    let load_timing = Some(LoadBreakdown {
        csv_read_ms: read_ms,
        csv_parse_ms: parse_ms,
        session_ms: service_load_timing.session.as_secs_f64() * 1000.0,
        fingerprint_ms: service_load_timing.fingerprint.as_secs_f64() * 1000.0,
        cache_hit,
        cache_fingerprint_ms,
        ipc_read_ms,
        cache_write_ms,
        cache_evicted_bytes,
        cache_evicted_files,
    });

    if load_only {
        sessions.close(&sid).await;
        return Ok(vec![CaseTiming {
            case: "load",
            ms: load_ms,
            rows: loaded.rows,
            write_timing: None,
            load_timing,
        }]);
    }

    if autosave {
        let handle = sessions.get(&sid).await.map_err(|e| e.to_string())?;
        let mut s = handle.write().await;
        s.state.autosave = AutoSaveConfig {
            enabled: true,
            mode: AutoSaveMode::AfterOperation,
            strategy: AutoSaveStrategy::Overwrite,
            ..Default::default()
        };
    }

    // filter
    let t = Instant::now();
    let filtered = svc
        .commit(&sid, "filter", |d| {
            tf::filter_rows(
                d,
                &[(
                    "amount".to_string(),
                    ">".to_string(),
                    Some(serde_json::json!(5000)),
                )],
                "and",
            )
        })
        .await
        .map_err(|e| e.to_string())?;
    let filter_ms = t.elapsed().as_secs_f64() * 1000.0;
    let filter_write_timing = filtered
        .save
        .as_ref()
        .and_then(|status| status.write_timing.clone());

    // add_column
    let t = Instant::now();
    let added = svc
        .commit(&sid, "add_column", |d| {
            tf::add_constant_column(d, "flag", &serde_json::json!(1))
        })
        .await
        .map_err(|e| e.to_string())?;
    let edit_ms = t.elapsed().as_secs_f64() * 1000.0;
    let edit_write_timing = added
        .save
        .as_ref()
        .and_then(|status| status.write_timing.clone());

    // undo
    let t = Instant::now();
    let undone = svc.undo(&sid).await.map_err(|e| e.to_string())?;
    let undo_ms = t.elapsed().as_secs_f64() * 1000.0;
    let undo_write_timing = undone
        .save
        .as_ref()
        .and_then(|status| status.write_timing.clone());

    // redo
    let t = Instant::now();
    let redone = svc.redo(&sid).await.map_err(|e| e.to_string())?;
    let redo_ms = t.elapsed().as_secs_f64() * 1000.0;
    let redo_write_timing = redone
        .save
        .as_ref()
        .and_then(|status| status.write_timing.clone());

    // save
    let out = std::env::temp_dir().join("bench_engine_out.csv");
    let t = Instant::now();
    let (_, save_write_timing) = svc
        .save_with_timing(&sid, &out)
        .await
        .map_err(|e| e.to_string())?;
    let save_ms = t.elapsed().as_secs_f64() * 1000.0;
    let save_rows = svc.frame(&sid).await.map_err(|e| e.to_string())?.height();
    let _ = std::fs::remove_file(&out);

    // sort: nhiều cột (category tăng, amount giảm) trên bảng sau flow.
    let t = Instant::now();
    let sorted = svc
        .commit(&sid, "sort", |d| {
            tf::sort_data(
                d,
                &[
                    ("category".to_string(), true),
                    ("amount".to_string(), false),
                ],
            )
        })
        .await
        .map_err(|e| e.to_string())?;
    let sort_ms = t.elapsed().as_secs_f64() * 1000.0;
    let sort_write_timing = sorted
        .save
        .as_ref()
        .and_then(|status| status.write_timing.clone());

    // group: count/sum/mean theo category.
    let mut aggs = std::collections::BTreeMap::new();
    aggs.insert("id".to_string(), "count".to_string());
    aggs.insert("amount".to_string(), "sum".to_string());
    aggs.insert("qty".to_string(), "mean".to_string());
    let t = Instant::now();
    let grouped = svc
        .commit(&sid, "group_by", move |d| {
            tf::group_by_aggregate(d, &["category".to_string()], &aggs)
        })
        .await
        .map_err(|e| e.to_string())?;
    let group_ms = t.elapsed().as_secs_f64() * 1000.0;
    let group_write_timing = grouped
        .save
        .as_ref()
        .and_then(|status| status.write_timing.clone());

    sessions.close(&sid).await;

    let _ = csv;
    Ok(vec![
        CaseTiming {
            case: "load",
            ms: load_ms,
            rows: loaded.rows,
            write_timing: None,
            load_timing,
        },
        CaseTiming {
            case: "filter",
            ms: filter_ms,
            rows: filtered.rows,
            write_timing: filter_write_timing,
            load_timing: None,
        },
        CaseTiming {
            case: "add_column",
            ms: edit_ms,
            rows: added.rows,
            write_timing: edit_write_timing,
            load_timing: None,
        },
        CaseTiming {
            case: "undo",
            ms: undo_ms,
            rows: undone.rows,
            write_timing: undo_write_timing,
            load_timing: None,
        },
        CaseTiming {
            case: "redo",
            ms: redo_ms,
            rows: redone.rows,
            write_timing: redo_write_timing,
            load_timing: None,
        },
        CaseTiming {
            case: "save",
            ms: save_ms,
            rows: save_rows,
            write_timing: Some(save_write_timing),
            load_timing: None,
        },
        CaseTiming {
            case: "sort",
            ms: sort_ms,
            rows: sorted.rows,
            write_timing: sort_write_timing,
            load_timing: None,
        },
        CaseTiming {
            case: "group_by",
            ms: group_ms,
            rows: grouped.rows,
            write_timing: group_write_timing,
            load_timing: None,
        },
    ])
}

/// Chạy benchmark engine và in JSON ra stdout.
pub async fn run(
    csv: PathBuf,
    runs: usize,
    warmup: usize,
    autosave: bool,
    read_threads: Option<usize>,
    read_rechunk: bool,
    read_low_memory: bool,
    fixture_schema: bool,
    read_chunk_size: Option<usize>,
    cache_dir: Option<PathBuf>,
    cache_max_bytes: u64,
    load_only: bool,
) -> Result<(), String> {
    if read_chunk_size == Some(0) {
        return Err("read chunk size phải lớn hơn 0".to_string());
    }

    let cache_cleanup_started = Instant::now();
    let initial_prune = if let Some(cache_dir) = cache_dir.as_deref() {
        std::fs::create_dir_all(cache_dir).map_err(|e| e.to_string())?;
        prune_cache(cache_dir, cache_max_bytes).map_err(|e| e.to_string())?
    } else {
        CachePruneStats::default()
    };
    let cache_cleanup_ms = cache_cleanup_started.elapsed().as_secs_f64() * 1000.0;
    let mut cache_evicted_bytes = initial_prune.bytes;
    let mut cache_evicted_files = initial_prune.files;

    let mut all: Vec<CaseTiming> = Vec::new();
    let mut rows_by_case = serde_json::Map::new();

    for i in 0..(runs + warmup) {
        // Bản sao riêng mỗi lượt: auto-save overwrite không được đụng fixture.
        let work = std::env::temp_dir().join(format!("bench_engine_work_{i}.csv"));
        std::fs::copy(&csv, &work).map_err(|e| e.to_string())?;

        let timings = one_run(
            &csv,
            &work,
            autosave,
            read_threads,
            read_rechunk,
            read_low_memory,
            fixture_schema,
            read_chunk_size,
            cache_dir.as_deref(),
            cache_max_bytes,
            load_only,
        )
        .await?;
        let _ = std::fs::remove_file(&work);

        for timing in &timings {
            if let Some(load) = &timing.load_timing {
                cache_evicted_bytes = cache_evicted_bytes.saturating_add(load.cache_evicted_bytes);
                cache_evicted_files += load.cache_evicted_files;
            }
        }

        if i >= warmup {
            for timing in &timings {
                rows_by_case.insert(timing.case.to_string(), serde_json::json!(timing.rows));
            }
            all.extend(timings);
        }
    }

    // Trả cả samples thô lẫn tổng hợp, để harness tính thống kê từ dữ liệu thật.
    let mut raw = serde_json::Map::new();
    let mut out = serde_json::Map::new();
    let write_timings: Vec<serde_json::Value> = all
        .iter()
        .filter_map(|timing| {
            timing.write_timing.as_ref().map(|write| {
                serde_json::json!({
                    "case": timing.case,
                    "acquire_ms": write.acquire.as_secs_f64() * 1000.0,
                    "fingerprint_before_ms": write.fingerprint_before.as_secs_f64() * 1000.0,
                    "writer_ms": write.writer.as_secs_f64() * 1000.0,
                    "file_sync_ms": write.file_sync.as_secs_f64() * 1000.0,
                    "replace_ms": write.replace.as_secs_f64() * 1000.0,
                    "directory_sync_ms": write.directory_sync.as_secs_f64() * 1000.0,
                    "fingerprint_after_ms": write.fingerprint_after.as_secs_f64() * 1000.0,
                })
            })
        })
        .collect();
    let load_timings: Vec<serde_json::Value> = all
        .iter()
        .filter_map(|timing| {
            timing.load_timing.as_ref().map(|load| {
                serde_json::json!({
                    "csv_read_ms": load.csv_read_ms,
                    "csv_parse_ms": load.csv_parse_ms,
                    "session_ms": load.session_ms,
                    "fingerprint_ms": load.fingerprint_ms,
                    "cache_hit": load.cache_hit,
                    "cache_fingerprint_ms": load.cache_fingerprint_ms,
                    "ipc_read_ms": load.ipc_read_ms,
                    "cache_write_ms": load.cache_write_ms,
                    "cache_evicted_bytes": load.cache_evicted_bytes,
                    "cache_evicted_files": load.cache_evicted_files,
                })
            })
        })
        .collect();
    for case in [
        "load",
        "filter",
        "add_column",
        "undo",
        "redo",
        "save",
        "sort",
        "group_by",
    ] {
        let mut times: Vec<f64> = all
            .iter()
            .filter(|t| t.case == case)
            .map(|t| t.ms)
            .collect();
        if times.is_empty() {
            continue;
        }
        times.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let n = times.len();
        let median = if n % 2 == 0 {
            (times[n / 2 - 1] + times[n / 2]) / 2.0
        } else {
            times[n / 2]
        };
        let p95 = times[((0.95 * (n as f64 - 1.0)).round() as usize).min(n - 1)];
        out.insert(
            case.to_string(),
            serde_json::json!({
                "median_ms": (median * 100.0).round() / 100.0,
                "p95_ms": (p95 * 100.0).round() / 100.0,
                "min_ms": (times[0] * 100.0).round() / 100.0,
                "max_ms": (times[n - 1] * 100.0).round() / 100.0,
                "runs": n,
            }),
        );
        raw.insert(
            case.to_string(),
            serde_json::json!(times
                .iter()
                .map(|t| (t * 100.0).round() / 100.0)
                .collect::<Vec<f64>>()),
        );
    }

    let cache_bytes = if let Some(cache_dir) = cache_dir.as_deref() {
        cache_size_bytes(cache_dir).map_err(|e| e.to_string())?
    } else {
        0
    };

    println!(
        "{}",
        serde_json::json!({
            "config": "rust_engine",
            "autosave": autosave,
            "read_threads": read_threads,
            "read_rechunk": read_rechunk,
            "read_low_memory": read_low_memory,
            "fixture_schema": fixture_schema,
            "read_chunk_size": read_chunk_size,
            "cache_dir": cache_dir,
            "arrow_cache_format_version": ARROW_CACHE_FORMAT_VERSION,
            "polars_version": polars::VERSION,
            "cache_max_bytes": cache_max_bytes,
            "cache_maintenance": {
                "startup_ms": cache_cleanup_ms,
                "evicted_bytes": cache_evicted_bytes,
                "evicted_files": cache_evicted_files,
                "current_bytes": cache_bytes,
            },
            "load_only": load_only,
            "peak_rss_kb": peak_rss_kb(),
            "rows_by_case": rows_by_case,
            "write_timings": write_timings,
            "load_timings": load_timings,
            "results": out,
            "samples_ms": raw,
        })
    );
    Ok(())
}
