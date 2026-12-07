//! One measured benchmark iteration over the engine.

use std::sync::Arc;
use std::time::Instant;

use crate::features::csv::autosave::config::{AutoSaveConfig, AutoSaveMode, AutoSaveStrategy};
use crate::features::csv::engine::transformations as tf;
use crate::features::csv::service::CsvService;
use crate::features::csv::session::manager::SessionManager;
use crate::shared::file_io::write_coordinator::{WriteCoordinator, WriteTiming};

use super::cache::read_csv_cached;
use super::reader::{read_csv, CacheOptions, ReadOptions};

/// Result of one measured case.
#[derive(Debug, Clone)]
pub(super) struct CaseTiming {
    pub(super) case: &'static str,
    pub(super) ms: f64,
    pub(super) rows: usize,
    pub(super) write_timing: Option<WriteTiming>,
    pub(super) load_timing: Option<LoadBreakdown>,
}

#[derive(Debug, Clone)]
pub(super) struct LoadBreakdown {
    pub(super) csv_read_ms: f64,
    pub(super) csv_parse_ms: f64,
    pub(super) session_ms: f64,
    pub(super) fingerprint_ms: f64,
    pub(super) cache_hit: bool,
    pub(super) cache_fingerprint_ms: f64,
    pub(super) ipc_read_ms: f64,
    pub(super) cache_write_ms: f64,
    pub(super) cache_evicted_bytes: u64,
    pub(super) cache_evicted_files: usize,
}
/// Run one full measured iteration.
pub(super) async fn one_run(
    csv: &std::path::Path,
    work: &std::path::Path,
    autosave: bool,
    read: &ReadOptions,
    cache: &CacheOptions,
    load_only: bool,
) -> Result<Vec<CaseTiming>, String> {
    let coord = Arc::new(WriteCoordinator::new());
    let sessions = Arc::new(SessionManager::new(100, 60, 100, coord.clone()));
    let svc = CsvService::new(sessions.clone(), coord);

    let sid = sessions.create().await.map_err(|e| e.to_string())?;

    // load: split read_csv and svc.load to see the cost of each part.
    let cached = if let Some(cache_dir) = cache.dir.as_deref() {
        Some(read_csv_cached(work, cache_dir, read, cache.max_bytes)?)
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
            let df = read_csv(work, read)?;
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

    // sort: multiple columns (category ascending, amount descending) on the frame after the flow.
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
