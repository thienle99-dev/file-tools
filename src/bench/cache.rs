//! Arrow IPC cache for repeated CSV reads in the bench command.

use std::path::{Path, PathBuf};

use polars::prelude::*;
use polars_io::ipc::{IpcReader, IpcWriter};

use crate::shared::file_io::write_coordinator::{self, Fingerprint};

use super::reader::{read_csv, ReadOptions};

pub(super) const ARROW_CACHE_FORMAT_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct CachePruneStats {
    pub(super) bytes: u64,
    pub(super) files: usize,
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
pub(super) fn prune_cache(cache_dir: &Path, max_bytes: u64) -> std::io::Result<CachePruneStats> {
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

pub(super) fn cache_size_bytes(cache_dir: &Path) -> std::io::Result<u64> {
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

pub(super) struct CachedRead {
    pub(super) frame: DataFrame,
    pub(super) fingerprint: Fingerprint,
    pub(super) hit: bool,
    pub(super) fingerprint_ms: f64,
    pub(super) ipc_read_ms: f64,
    pub(super) write_ms: f64,
    pub(super) parse_ms: f64,
    pub(super) evicted: CachePruneStats,
}

pub(super) fn read_csv_cached(
    path: &Path,
    cache_dir: &Path,
    read: &ReadOptions,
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
        "cache_format={ARROW_CACHE_FORMAT_VERSION};polars={};threads={:?};rechunk={};low_memory={};schema={};chunk={:?}",
        polars::VERSION,
        read.threads,
        read.rechunk,
        read.low_memory,
        read.fixture_schema,
        read.chunk_size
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
    let frame = read_csv(path, read)?;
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
