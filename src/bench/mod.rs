//! Measure the CSV engine directly, without the MCP transport.
//!
//! Purpose: separate serialization/transport overhead from engine cost, to
//! compare fairly with the Python + Polars prototype (also measured directly).
//!
//! Run:
//!     file-tools bench --csv <path> --runs 10 --warmup 3 [--autosave]

mod cache;
mod reader;
mod run_once;
mod sys;

use std::path::PathBuf;
use std::time::Instant;

use cache::{cache_size_bytes, prune_cache, CachePruneStats, ARROW_CACHE_FORMAT_VERSION};
pub use reader::{CacheOptions, ReadOptions};
use run_once::{one_run, CaseTiming};
use sys::peak_rss_kb;
/// Run the engine benchmark and print JSON to stdout.
pub async fn run(
    csv: PathBuf,
    runs: usize,
    warmup: usize,
    autosave: bool,
    read: ReadOptions,
    cache: CacheOptions,
    load_only: bool,
) -> Result<(), String> {
    if read.chunk_size == Some(0) {
        return Err("read chunk size phải lớn hơn 0".to_string());
    }

    let cache_cleanup_started = Instant::now();
    let initial_prune = if let Some(cache_dir) = cache.dir.as_deref() {
        std::fs::create_dir_all(cache_dir).map_err(|e| e.to_string())?;
        prune_cache(cache_dir, cache.max_bytes).map_err(|e| e.to_string())?
    } else {
        CachePruneStats::default()
    };
    let cache_cleanup_ms = cache_cleanup_started.elapsed().as_secs_f64() * 1000.0;
    let mut cache_evicted_bytes = initial_prune.bytes;
    let mut cache_evicted_files = initial_prune.files;

    let mut all: Vec<CaseTiming> = Vec::new();
    let mut rows_by_case = serde_json::Map::new();

    for i in 0..(runs + warmup) {
        // Separate copy per iteration: auto-save overwrite must not touch the fixture.
        let work = std::env::temp_dir().join(format!("bench_engine_work_{i}.csv"));
        std::fs::copy(&csv, &work).map_err(|e| e.to_string())?;

        let timings = one_run(&csv, &work, autosave, &read, &cache, load_only).await?;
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

    // Return both raw samples and aggregates, so the harness computes statistics from real data.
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
        // A p95 from fewer than 30 observations is not decision-grade; leave it
        // absent (null) instead of implying precision, matching the harness policy.
        let p95 = if n >= 30 {
            Some(times[((0.95 * (n as f64 - 1.0)).round() as usize).min(n - 1)])
        } else {
            None
        };
        out.insert(
            case.to_string(),
            serde_json::json!({
                "median_ms": (median * 100.0).round() / 100.0,
                "p95_ms": p95.map(|v| (v * 100.0).round() / 100.0),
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

    let cache_bytes = if let Some(cache_dir) = cache.dir.as_deref() {
        cache_size_bytes(cache_dir).map_err(|e| e.to_string())?
    } else {
        0
    };

    println!(
        "{}",
        serde_json::json!({
            "config": "rust_engine",
            "autosave": autosave,
            "read_threads": read.threads,
            "read_rechunk": read.rechunk,
            "read_low_memory": read.low_memory,
            "fixture_schema": read.fixture_schema,
            "read_chunk_size": read.chunk_size,
            "cache_dir": cache.dir,
            "arrow_cache_format_version": ARROW_CACHE_FORMAT_VERSION,
            "polars_version": polars::VERSION,
            "cache_max_bytes": cache.max_bytes,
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
