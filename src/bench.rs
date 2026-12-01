//! Đo engine CSV trực tiếp, không qua MCP transport.
//!
//! Mục đích: tách overhead serialization/transport khỏi chi phí engine, để so
//! cân bằng với prototype Python + Polars (cũng đo engine trực tiếp).
//!
//! Chạy:
//!     file-tools bench --csv <path> --runs 10 --warmup 3 [--autosave]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use polars::prelude::*;

use crate::features::csv::autosave::config::{AutoSaveConfig, AutoSaveMode, AutoSaveStrategy};
use crate::features::csv::engine::transformations as tf;
use crate::features::csv::service::CsvService;
use crate::features::csv::session::manager::SessionManager;
use crate::shared::file_io::write_coordinator::{WriteCoordinator, WriteTiming};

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
    pub session_ms: f64,
    pub fingerprint_ms: f64,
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
) -> Result<Vec<CaseTiming>, String> {
    let coord = Arc::new(WriteCoordinator::new());
    let sessions = Arc::new(SessionManager::new(100, 60, 100, coord.clone()));
    let svc = CsvService::new(sessions.clone(), coord);

    let sid = sessions.create().await.map_err(|e| e.to_string())?;

    // load: tách read_csv và svc.load để thấy chi phí từng phần.
    let t = Instant::now();
    let df = read_csv(
        work,
        read_threads,
        read_rechunk,
        read_low_memory,
        fixture_schema,
        read_chunk_size,
    )?;
    let read_ms = t.elapsed().as_secs_f64() * 1000.0;

    let t = Instant::now();
    let (loaded, service_load_timing) = svc
        .load_with_timing(&sid, df, Some(work.to_path_buf()))
        .await
        .map_err(|e| e.to_string())?;
    let commit_ms = t.elapsed().as_secs_f64() * 1000.0;
    let load_ms = read_ms + commit_ms;
    let load_timing = Some(LoadBreakdown {
        csv_read_ms: read_ms,
        session_ms: service_load_timing.session.as_secs_f64() * 1000.0,
        fingerprint_ms: service_load_timing.fingerprint.as_secs_f64() * 1000.0,
    });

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
    ])
}

/// Chạy benchmark engine và in JSON ra stdout.
pub async fn run(csv: PathBuf, runs: usize, warmup: usize, autosave: bool) -> Result<(), String> {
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
        )
        .await?;
        let _ = std::fs::remove_file(&work);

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
                    "session_ms": load.session_ms,
                    "fingerprint_ms": load.fingerprint_ms,
                })
            })
        })
        .collect();
    for case in ["load", "filter", "add_column", "undo", "redo", "save"] {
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
