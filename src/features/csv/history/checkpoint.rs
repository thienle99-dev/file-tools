//! Durable CSV session checkpoints.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use polars::prelude::*;
use serde::{Deserialize, Serialize};

use super::History;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub session_id: String,
    #[serde(default)]
    pub revision_seq: u64,
    pub current_seq: u64,
    pub dirty_revision: Option<u64>,
    #[serde(default)]
    pub checkpoints: BTreeMap<u64, CheckpointEntry>,
    #[serde(default)]
    pub operation_logs: BTreeMap<u64, OperationLogEntry>,
    /// Revision IDs exposed as undo/redo history. A checkpoint preceding this
    /// set may be retained only as a replay anchor.
    #[serde(default)]
    pub retained_revision_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckpointEntry {
    pub seq: u64,
    pub operation: String,
    pub file: String,
    #[serde(default)]
    pub revision_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OperationLogEntry {
    pub seq: u64,
    pub operation: String,
    pub file: String,
    pub revision_id: String,
    #[serde(default)]
    pub parent_revision_id: String,
}

/// Versioned normalized arguments required to replay one deterministic edit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersistedOperation {
    pub version: u32,
    pub name: String,
    pub arguments: serde_json::Value,
}

pub const CHECKPOINT_INTERVAL: u64 = 5;

pub fn is_safe_session_id(session_id: &str) -> bool {
    !session_id.is_empty()
        && session_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn manifest_path(manifest_dir: &Path, session_id: &str) -> Option<PathBuf> {
    is_safe_session_id(session_id).then(|| manifest_dir.join(format!("{session_id}.manifest.json")))
}

fn checkpoint_path(
    manifest_dir: &Path,
    session_id: &str,
    entry: &CheckpointEntry,
) -> Option<PathBuf> {
    let legacy_name = format!("checkpoint_{session_id}_{}.ipc", entry.seq);
    let immutable_prefix = format!("checkpoint_{session_id}_{}_", entry.seq);
    let is_immutable_name = entry
        .file
        .strip_prefix(&immutable_prefix)
        .is_some_and(|suffix| {
            suffix.strip_suffix(".ipc").is_some_and(|id| {
                !id.is_empty()
                    && id
                        .bytes()
                        .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
            })
        });
    if !is_safe_session_id(session_id) || (entry.file != legacy_name && !is_immutable_name) {
        return None;
    }
    let relative = Path::new(&entry.file);
    if relative.components().count() != 1
        || !matches!(relative.components().next(), Some(Component::Normal(_)))
    {
        return None;
    }
    Some(manifest_dir.join(relative))
}

fn operation_log_path(
    manifest_dir: &Path,
    session_id: &str,
    entry: &OperationLogEntry,
) -> Option<PathBuf> {
    let prefix = format!("operation_{session_id}_{}_", entry.seq);
    let valid_suffix = entry
        .file
        .strip_prefix(&prefix)
        .and_then(|s| s.strip_suffix(".json"))
        .is_some_and(|id| {
            !id.is_empty()
                && id
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
        });
    if !is_safe_session_id(session_id) || !valid_suffix {
        return None;
    }
    let relative = Path::new(&entry.file);
    if relative.components().count() != 1
        || !matches!(relative.components().next(), Some(Component::Normal(_)))
    {
        return None;
    }
    Some(manifest_dir.join(relative))
}

pub fn read_operation_log(
    manifest_dir: &Path,
    session_id: &str,
    entry: &OperationLogEntry,
) -> Option<PersistedOperation> {
    let path = operation_log_path(manifest_dir, session_id, entry)?;
    let file = std::fs::File::open(path).ok()?;
    serde_json::from_reader(file).ok()
}

/// Persist one immutable normalized-operation record before replacing the manifest.
pub fn write_operation_log_artifact(
    manifest_dir: &Path,
    session_id: &str,
    seq: u64,
    operation: &str,
    revision_id: &str,
    parent_revision_id: &str,
    payload: &PersistedOperation,
) -> std::io::Result<OperationLogEntry> {
    if !is_safe_session_id(session_id) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "unsafe checkpoint session id",
        ));
    }
    std::fs::create_dir_all(manifest_dir)?;
    let filename = format!("operation_{session_id}_{seq}_{}.json", uuid::Uuid::new_v4());
    let path = manifest_dir.join(&filename);
    let tmp = tempfile::NamedTempFile::new_in(manifest_dir)?;
    serde_json::to_writer(tmp.as_file(), payload)?;
    tmp.as_file().sync_all()?;
    tmp.persist(&path).map_err(|e| e.error)?;
    std::fs::File::open(manifest_dir)?.sync_all()?;
    Ok(OperationLogEntry {
        seq,
        operation: operation.to_string(),
        file: filename,
        revision_id: revision_id.to_string(),
        parent_revision_id: parent_revision_id.to_string(),
    })
}

pub fn remove_checkpoint_file(
    manifest_dir: &Path,
    session_id: &str,
    entry: &CheckpointEntry,
) -> std::io::Result<()> {
    let path = checkpoint_path(manifest_dir, session_id, entry).ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "unsafe checkpoint path")
    })?;
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

pub fn remove_operation_log_file(
    manifest_dir: &Path,
    session_id: &str,
    entry: &OperationLogEntry,
) -> std::io::Result<()> {
    let path = operation_log_path(manifest_dir, session_id, entry).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "unsafe operation log path",
        )
    })?;
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

pub fn read_manifest(path: &Path) -> Option<Manifest> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
}

/// Remove managed checkpoint files that a validated manifest no longer references.
///
/// Call only after the manifest and every referenced checkpoint have been read
/// successfully. Invalid or incomplete sessions must keep their artifacts for
/// diagnosis and possible recovery.
pub fn cleanup_unreferenced_checkpoint_files(
    manifest_dir: &Path,
    manifest: &Manifest,
) -> std::io::Result<usize> {
    if !is_safe_session_id(&manifest.session_id) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "unsafe checkpoint session id",
        ));
    }
    let referenced: std::collections::HashSet<&str> = manifest
        .checkpoints
        .values()
        .map(|entry| entry.file.as_str())
        .collect();
    let referenced_logs: std::collections::HashSet<&str> = manifest
        .operation_logs
        .values()
        .map(|entry| entry.file.as_str())
        .collect();
    let entries = match std::fs::read_dir(manifest_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };

    let prefix = format!("checkpoint_{}_", manifest.session_id);
    let mut removed = 0;
    for entry in entries {
        let entry = entry?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if referenced.contains(name.as_str()) || referenced_logs.contains(name.as_str()) {
            continue;
        }
        let log_remainder = name
            .strip_prefix(&format!("operation_{}_", manifest.session_id))
            .and_then(|s| s.strip_suffix(".json"));
        if let Some(remainder) = log_remainder {
            let (seq_text, suffix) = remainder.split_once('_').unwrap_or(("", ""));
            if let Ok(seq) = seq_text.parse::<u64>() {
                let candidate = OperationLogEntry {
                    seq,
                    operation: String::new(),
                    file: name.clone(),
                    revision_id: String::new(),
                    parent_revision_id: String::new(),
                };
                if !suffix.is_empty()
                    && operation_log_path(manifest_dir, &manifest.session_id, &candidate).is_some()
                    && entry.file_type()?.is_file()
                {
                    match std::fs::remove_file(entry.path()) {
                        Ok(()) => removed += 1,
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                        Err(error) => return Err(error),
                    }
                }
            }
            continue;
        }
        let Some(remainder) = name
            .strip_prefix(&prefix)
            .and_then(|s| s.strip_suffix(".ipc"))
        else {
            continue;
        };
        let seq_text = remainder.split('_').next().unwrap_or_default();
        let Ok(seq) = seq_text.parse::<u64>() else {
            continue;
        };
        let candidate = CheckpointEntry {
            seq,
            operation: String::new(),
            file: name,
            revision_id: String::new(),
        };
        let Some(path) = checkpoint_path(manifest_dir, &manifest.session_id, &candidate) else {
            continue;
        };
        if !entry.file_type()?.is_file() {
            continue;
        }
        match std::fs::remove_file(path) {
            Ok(()) => removed += 1,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    if removed > 0 {
        std::fs::File::open(manifest_dir)?.sync_all()?;
    }
    Ok(removed)
}

/// Atomic replacement with a unique same-directory temporary file.
pub fn write_manifest(path: &Path, manifest: &Manifest) -> std::io::Result<()> {
    write_manifest_with_directory_sync(path, manifest, |dir| std::fs::File::open(dir)?.sync_all())
}

fn write_manifest_with_directory_sync<F>(
    path: &Path,
    manifest: &Manifest,
    sync_directory: F,
) -> std::io::Result<()>
where
    F: FnOnce(&Path) -> std::io::Result<()>,
{
    let dir = path
        .parent()
        .ok_or_else(|| std::io::Error::other("manifest has no parent"))?;
    std::fs::create_dir_all(dir)?;
    let tmp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(tmp.as_file(), manifest)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| e.error)?;
    sync_directory(dir)
}

pub fn write_checkpoint(
    manifest_dir: &Path,
    manifest: Manifest,
    seq: u64,
    operation: &str,
    revision_id: &str,
    frame: &DataFrame,
) -> std::io::Result<Manifest> {
    write_checkpoint_with_manifest_writer(
        manifest_dir,
        manifest,
        seq,
        operation,
        revision_id,
        frame,
        write_manifest,
    )
}

/// Write a checkpoint artifact without committing the manifest. The caller
/// includes this reference in a manifest and replaces the manifest as the
/// durable revision commit point.
pub fn write_checkpoint_artifact(
    manifest_dir: &Path,
    session_id: &str,
    seq: u64,
    operation: &str,
    revision_id: &str,
    frame: &DataFrame,
) -> std::io::Result<CheckpointEntry> {
    if !is_safe_session_id(session_id) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "unsafe checkpoint session id",
        ));
    }
    std::fs::create_dir_all(manifest_dir)?;
    let filename = format!("checkpoint_{session_id}_{seq}_{}.ipc", uuid::Uuid::new_v4());
    let path = manifest_dir.join(&filename);
    let tmp = tempfile::NamedTempFile::new_in(manifest_dir)?;
    let mut clone = frame.clone();
    polars_io::ipc::IpcWriter::new(tmp.reopen()?)
        .finish(&mut clone)
        .map_err(std::io::Error::other)?;
    tmp.as_file().sync_all()?;
    tmp.persist(&path).map_err(|e| e.error)?;
    std::fs::File::open(manifest_dir)?.sync_all()?;
    Ok(CheckpointEntry {
        seq,
        operation: operation.to_string(),
        file: filename,
        revision_id: revision_id.to_string(),
    })
}

fn write_checkpoint_with_manifest_writer<F>(
    manifest_dir: &Path,
    mut manifest: Manifest,
    seq: u64,
    operation: &str,
    revision_id: &str,
    frame: &DataFrame,
    write_manifest_fn: F,
) -> std::io::Result<Manifest>
where
    F: FnOnce(&Path, &Manifest) -> std::io::Result<()>,
{
    if !is_safe_session_id(&manifest.session_id) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "unsafe checkpoint session id",
        ));
    }
    std::fs::create_dir_all(manifest_dir)?;
    // Checkpoint files are immutable. A new artifact must never overwrite one
    // that the old manifest may still reference if the manifest commit fails.
    let filename = format!(
        "checkpoint_{}_{}_{}.ipc",
        manifest.session_id,
        seq,
        uuid::Uuid::new_v4()
    );
    let filepath = manifest_dir.join(&filename);
    let tmp = tempfile::NamedTempFile::new_in(manifest_dir)?;
    let mut clone = frame.clone();
    polars_io::ipc::IpcWriter::new(tmp.reopen()?)
        .finish(&mut clone)
        .map_err(std::io::Error::other)?;
    tmp.as_file().sync_all()?;
    tmp.persist(&filepath).map_err(|e| e.error)?;

    manifest.checkpoints.insert(
        seq,
        CheckpointEntry {
            seq,
            operation: operation.to_string(),
            file: filename,
            revision_id: revision_id.to_string(),
        },
    );
    manifest.current_seq = seq;
    manifest.revision_seq = manifest.revision_seq.max(seq);
    let path = manifest_dir.join(format!("{}.manifest.json", manifest.session_id));
    if let Err(err) = write_manifest_fn(&path, &manifest) {
        // The manifest may already have been replaced before its parent
        // directory sync failed. Keep the immutable checkpoint so a visible
        // manifest can never point at an artifact removed here. If replacement
        // did not happen, this file is an unreferenced orphan for later cleanup.
        return Err(err);
    }
    Ok(manifest)
}

pub fn read_latest_checkpoint(manifest_dir: &Path, manifest: &Manifest) -> Option<DataFrame> {
    let entry = manifest.checkpoints.get(&manifest.current_seq)?;
    let path = checkpoint_path(manifest_dir, &manifest.session_id, entry)?;
    IpcReader::new(std::fs::File::open(path).ok()?)
        .finish()
        .ok()
}

/// Commit the smaller manifest first; old files remain available if that fails.
pub fn apply_retention(
    manifest_dir: &Path,
    mut manifest: Manifest,
    max_history: usize,
) -> Manifest {
    // Versioned manifests retain a bounded visible revision list and the
    // replay chain to its nearest checkpoint in the service commit path.
    // Preserve that chain; checkpoint-count retention only applies to legacy
    // manifests that contain full snapshots for every revision.
    if !manifest.operation_logs.is_empty() || !manifest.retained_revision_ids.is_empty() {
        return manifest;
    }
    let Some(manifest_file) = manifest_path(manifest_dir, &manifest.session_id) else {
        return manifest;
    };
    let excess = manifest
        .checkpoints
        .len()
        .saturating_sub(max_history.max(1));
    let obsolete: Vec<_> = manifest
        .checkpoints
        .keys()
        .filter(|seq| **seq != manifest.current_seq)
        .take(excess)
        .copied()
        .collect();
    if obsolete.is_empty() {
        return manifest;
    }
    let removed: Vec<_> = obsolete
        .iter()
        .filter_map(|seq| manifest.checkpoints.remove(seq))
        .collect();
    if !manifest.checkpoints.contains_key(&manifest.current_seq) {
        if let Some(seq) = manifest.checkpoints.keys().next_back() {
            manifest.current_seq = *seq;
        }
    }
    if write_manifest(&manifest_file, &manifest).is_ok() {
        for entry in removed {
            let _ = remove_checkpoint_file(manifest_dir, &manifest.session_id, &entry);
        }
    } else {
        for entry in removed {
            manifest.checkpoints.insert(entry.seq, entry);
        }
    }
    manifest
}

pub fn build_history_from_manifest(
    manifest_dir: &Path,
    session_id: &str,
    max_history: usize,
    manifest: Manifest,
) -> Option<(History, DataFrame, String)> {
    if !is_safe_session_id(session_id) || session_id != manifest.session_id {
        return None;
    }
    let mut records = BTreeMap::<u64, (String, String, Option<DataFrame>)>::new();
    for (seq, entry) in &manifest.checkpoints {
        if *seq != entry.seq || records.contains_key(seq) {
            return None;
        }
        let file = std::fs::File::open(checkpoint_path(manifest_dir, session_id, entry)?).ok()?;
        let frame = IpcReader::new(file).finish().ok()?;
        records.insert(
            *seq,
            (
                entry.revision_id.clone(),
                entry.operation.clone(),
                Some(frame),
            ),
        );
    }

    let mut log_payloads = BTreeMap::new();
    for (seq, entry) in &manifest.operation_logs {
        if *seq != entry.seq || records.contains_key(seq) {
            return None;
        }
        let payload = read_operation_log(manifest_dir, session_id, entry)?;
        if payload.name != entry.operation {
            return None;
        }
        records.insert(
            *seq,
            (entry.revision_id.clone(), entry.operation.clone(), None),
        );
        log_payloads.insert(*seq, (entry.parent_revision_id.clone(), payload));
    }

    let legacy_manifest =
        manifest.operation_logs.is_empty() && manifest.retained_revision_ids.is_empty();
    if records.is_empty() || !records.contains_key(&manifest.current_seq) {
        return None;
    }

    let mut frames_by_id = std::collections::HashMap::<String, DataFrame>::new();
    let mut generated_ids = std::collections::HashMap::<u64, String>::new();
    for (seq, (revision_id, operation, checkpoint)) in &records {
        let frame = if let Some(frame) = checkpoint {
            frame.clone()
        } else {
            let (parent_id, payload) = log_payloads.get(seq)?;
            let parent = frames_by_id.get(parent_id)?;
            crate::features::csv::history::operation::replay(parent, payload).ok()?
        };
        let id = if revision_id.is_empty() {
            format!("{session_id}_{seq:06}")
        } else {
            revision_id.clone()
        };
        if frames_by_id.insert(id.clone(), frame).is_some() {
            return None;
        }
        if revision_id.is_empty() {
            generated_ids.insert(*seq, id);
        }
        let _ = operation;
    }

    let visible_ids: Vec<String> = if legacy_manifest {
        records
            .iter()
            .map(|(seq, (id, _, _))| {
                if id.is_empty() {
                    generated_ids.get(seq).cloned()
                } else {
                    Some(id.clone())
                }
            })
            .collect::<Option<Vec<_>>>()?
    } else {
        manifest.retained_revision_ids.clone()
    };
    if visible_ids.is_empty() || visible_ids.iter().any(|id| !frames_by_id.contains_key(id)) {
        return None;
    }

    let mut history = History::new(session_id, max_history);
    for id in &visible_ids {
        let seq = records
            .iter()
            .find_map(|(seq, (record_id, _, _))| (record_id == id).then_some(*seq))
            .or_else(|| {
                generated_ids
                    .iter()
                    .find_map(|(seq, generated)| (generated == id).then_some(*seq))
            })?;
        let operation = records.get(&seq)?.1.clone();
        history.push_with_id(
            id.clone(),
            operation,
            std::sync::Arc::new(frames_by_id.get(id)?.clone()),
        );
    }

    let current_record = records.get(&manifest.current_seq)?;
    let current_id = if current_record.0.is_empty() {
        generated_ids.get(&manifest.current_seq)?.clone()
    } else {
        current_record.0.clone()
    };
    let step = history.restore(&current_id)?;
    Some((history, (*step.frame).clone(), current_record.1.clone()))
}

pub fn load_or_create_manifest(
    manifest_dir: &Path,
    session_id: &str,
    _max_history: usize,
) -> Manifest {
    let Some(path) = manifest_path(manifest_dir, session_id) else {
        return Manifest {
            session_id: session_id.to_string(),
            revision_seq: 0,
            current_seq: 0,
            dirty_revision: None,
            checkpoints: BTreeMap::new(),
            operation_logs: BTreeMap::new(),
            retained_revision_ids: Vec::new(),
        };
    };
    if let Some(manifest) = read_manifest(&path)
        .filter(|m| m.session_id == session_id && is_safe_session_id(&m.session_id))
    {
        manifest
    } else {
        Manifest {
            session_id: session_id.to_string(),
            revision_seq: 0,
            current_seq: 0,
            dirty_revision: None,
            checkpoints: BTreeMap::new(),
            operation_logs: BTreeMap::new(),
            retained_revision_ids: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_frame() -> DataFrame {
        df!("a" => [1i64, 2, 3], "b" => ["x", "y", "z"]).unwrap()
    }

    #[test]
    fn write_and_read_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.manifest.json");
        let manifest = Manifest {
            session_id: "s1".into(),
            revision_seq: 1,
            current_seq: 1,
            dirty_revision: None,
            checkpoints: BTreeMap::new(),
            operation_logs: BTreeMap::new(),
            retained_revision_ids: Vec::new(),
        };
        write_manifest(&path, &manifest).unwrap();
        assert_eq!(read_manifest(&path).unwrap().session_id, "s1");
    }

    #[test]
    fn write_and_read_checkpoint() {
        let dir = tempfile::tempdir().unwrap();
        let manifest = Manifest {
            session_id: "s1".into(),
            revision_seq: 0,
            current_seq: 0,
            dirty_revision: None,
            checkpoints: BTreeMap::new(),
            operation_logs: BTreeMap::new(),
            retained_revision_ids: Vec::new(),
        };
        let updated = write_checkpoint(
            dir.path(),
            manifest,
            1,
            "load",
            "s1_000001",
            &sample_frame(),
        )
        .unwrap();
        assert_eq!(
            read_latest_checkpoint(dir.path(), &updated)
                .unwrap()
                .height(),
            3
        );
    }

    #[test]
    fn checkpoint_write_reports_real_filesystem_directory_error() {
        let dir = tempfile::tempdir().unwrap();
        let not_a_directory = dir.path().join("checkpoint-store");
        std::fs::write(&not_a_directory, b"occupy the expected directory path").unwrap();
        let result = write_checkpoint(
            &not_a_directory,
            Manifest {
                session_id: "s1".into(),
                revision_seq: 0,
                current_seq: 0,
                dirty_revision: None,
                checkpoints: BTreeMap::new(),
                operation_logs: BTreeMap::new(),
                retained_revision_ids: Vec::new(),
            },
            1,
            "edit",
            "s1_000001",
            &sample_frame(),
        );
        assert!(
            result.is_err(),
            "a regular file cannot serve as the checkpoint directory"
        );
        assert_eq!(
            std::fs::read(&not_a_directory).unwrap(),
            b"occupy the expected directory path"
        );
    }

    #[test]
    fn writing_same_sequence_keeps_old_manifest_checkpoint_readable() {
        let dir = tempfile::tempdir().unwrap();
        let original = write_checkpoint(
            dir.path(),
            Manifest {
                session_id: "s1".into(),
                revision_seq: 0,
                current_seq: 0,
                dirty_revision: None,
                checkpoints: BTreeMap::new(),
                operation_logs: BTreeMap::new(),
                retained_revision_ids: Vec::new(),
            },
            0,
            "load",
            "s1_000001",
            &df!("a" => [1i64]).unwrap(),
        )
        .unwrap();

        let replacement = write_checkpoint(
            dir.path(),
            original.clone(),
            0,
            "load",
            "s1_000002",
            &df!("a" => [2i64]).unwrap(),
        )
        .unwrap();

        assert_ne!(
            original.checkpoints[&0].file,
            replacement.checkpoints[&0].file
        );
        assert_eq!(
            read_latest_checkpoint(dir.path(), &original)
                .unwrap()
                .column("a")
                .unwrap()
                .i64()
                .unwrap()
                .get(0),
            Some(1)
        );
    }

    #[test]
    fn manifest_failure_before_replace_keeps_previous_checkpoint_intact() {
        let dir = tempfile::tempdir().unwrap();
        let committed = write_checkpoint(
            dir.path(),
            Manifest {
                session_id: "s1".into(),
                revision_seq: 0,
                current_seq: 0,
                dirty_revision: None,
                checkpoints: BTreeMap::new(),
                operation_logs: BTreeMap::new(),
                retained_revision_ids: Vec::new(),
            },
            0,
            "load",
            "s1_000001",
            &df!("a" => [1i64]).unwrap(),
        )
        .unwrap();
        let manifest_path = dir.path().join("s1.manifest.json");
        let previous_manifest = dir.path().join("previous.manifest.json");
        std::fs::rename(&manifest_path, &previous_manifest).unwrap();
        std::fs::create_dir(&manifest_path).unwrap();

        let result = write_checkpoint(
            dir.path(),
            committed.clone(),
            1,
            "edit",
            "s1_000002",
            &df!("a" => [2i64]).unwrap(),
        );

        assert!(result.is_err(), "manifest replacement should fail");
        assert_eq!(
            read_latest_checkpoint(dir.path(), &committed)
                .unwrap()
                .column("a")
                .unwrap()
                .i64()
                .unwrap()
                .get(0),
            Some(1),
            "the previously committed revision must remain readable"
        );
        let persisted_prior = read_manifest(&previous_manifest).unwrap();
        assert_eq!(persisted_prior.current_seq, 0);
        assert!(persisted_prior.checkpoints.contains_key(&0));
    }

    #[test]
    fn directory_sync_failure_after_manifest_replace_keeps_committed_checkpoint_recoverable() {
        let dir = tempfile::tempdir().unwrap();
        let committed = write_checkpoint(
            dir.path(),
            Manifest {
                session_id: "s1".into(),
                revision_seq: 0,
                current_seq: 0,
                dirty_revision: None,
                checkpoints: BTreeMap::new(),
                operation_logs: BTreeMap::new(),
                retained_revision_ids: Vec::new(),
            },
            0,
            "load",
            "s1_000001",
            &df!("a" => [1i64]).unwrap(),
        )
        .unwrap();

        let result = write_checkpoint_with_manifest_writer(
            dir.path(),
            committed,
            1,
            "edit",
            "s1_000002",
            &df!("a" => [2i64]).unwrap(),
            |path, manifest| {
                write_manifest_with_directory_sync(path, manifest, |_| {
                    Err(std::io::Error::other("injected directory fsync failure"))
                })
            },
        );

        assert!(result.is_err(), "directory sync failure must be reported");
        let visible_manifest = read_manifest(&dir.path().join("s1.manifest.json"))
            .expect("manifest replacement should already be visible");
        assert_eq!(visible_manifest.current_seq, 1);
        let (history, recovered_frame, operation) =
            build_history_from_manifest(dir.path(), "s1", 100, visible_manifest)
                .expect("the replaced manifest and referenced checkpoint must recover");
        assert_eq!(operation, "edit");
        assert!(history.can_undo());
        assert_eq!(
            recovered_frame.column("a").unwrap().i64().unwrap().get(0),
            Some(2)
        );
    }

    #[test]
    fn operation_log_manifest_commit_recovers_across_both_crash_points() {
        fn prepare(dir: &Path) -> Manifest {
            write_checkpoint(
                dir,
                Manifest {
                    session_id: "s1".into(),
                    revision_seq: 0,
                    current_seq: 0,
                    dirty_revision: None,
                    checkpoints: BTreeMap::new(),
                    operation_logs: BTreeMap::new(),
                    retained_revision_ids: Vec::new(),
                },
                0,
                "load",
                "s1_000001",
                &df!("name" => ["one"]).unwrap(),
            )
            .unwrap()
        }

        let payload = PersistedOperation {
            version: 1,
            name: "update_column".into(),
            arguments: serde_json::json!({
                "column": "name", "operation": "upper", "value": null,
                "pattern": null, "replacement": null
            }),
        };

        let before_dir = tempfile::tempdir().unwrap();
        let committed = prepare(before_dir.path());
        let log = write_operation_log_artifact(
            before_dir.path(),
            "s1",
            1,
            "update_column",
            "s1_000002",
            "s1_000001",
            &payload,
        )
        .unwrap();
        let mut candidate = committed.clone();
        candidate.operation_logs.insert(1, log);
        candidate.current_seq = 1;
        candidate.revision_seq = 1;
        candidate.dirty_revision = Some(1);
        candidate.retained_revision_ids = vec!["s1_000001".into(), "s1_000002".into()];
        let manifest_path = before_dir.path().join("s1.manifest.json");
        let old_manifest = before_dir.path().join("old.manifest.json");
        std::fs::rename(&manifest_path, &old_manifest).unwrap();
        std::fs::create_dir(&manifest_path).unwrap();
        assert!(write_manifest(&manifest_path, &candidate).is_err());
        let old = read_manifest(&old_manifest).unwrap();
        let (_, old_frame, _) =
            build_history_from_manifest(before_dir.path(), "s1", 100, old).unwrap();
        assert_eq!(
            old_frame.column("name").unwrap().str().unwrap().get(0),
            Some("one"),
            "failure before manifest replacement leaves the old revision authoritative"
        );

        let after_dir = tempfile::tempdir().unwrap();
        let committed = prepare(after_dir.path());
        let log = write_operation_log_artifact(
            after_dir.path(),
            "s1",
            1,
            "update_column",
            "s1_000002",
            "s1_000001",
            &payload,
        )
        .unwrap();
        let mut candidate = committed;
        candidate.operation_logs.insert(1, log);
        candidate.current_seq = 1;
        candidate.revision_seq = 1;
        candidate.dirty_revision = Some(1);
        candidate.retained_revision_ids = vec!["s1_000001".into(), "s1_000002".into()];
        let manifest_path = after_dir.path().join("s1.manifest.json");
        assert!(
            write_manifest_with_directory_sync(&manifest_path, &candidate, |_| {
                Err(std::io::Error::other("injected directory fsync failure"))
            })
            .is_err()
        );
        let visible = read_manifest(&manifest_path).unwrap();
        let (history, frame, _) =
            build_history_from_manifest(after_dir.path(), "s1", 100, visible).unwrap();
        assert!(history.can_undo());
        assert_eq!(
            frame.column("name").unwrap().str().unwrap().get(0),
            Some("ONE"),
            "a replaced manifest and its operation log recover the committed revision"
        );
    }

    #[test]
    fn retention_keeps_current_checkpoint() {
        let dir = tempfile::tempdir().unwrap();
        let mut manifest = Manifest {
            session_id: "s1".into(),
            revision_seq: 0,
            current_seq: 0,
            dirty_revision: None,
            checkpoints: BTreeMap::new(),
            operation_logs: BTreeMap::new(),
            retained_revision_ids: Vec::new(),
        };
        for seq in 1..=3 {
            manifest = write_checkpoint(
                dir.path(),
                manifest,
                seq,
                "edit",
                &format!("s1_{seq:06}"),
                &sample_frame(),
            )
            .unwrap();
        }
        let retained = apply_retention(dir.path(), manifest, 2);
        assert_eq!(retained.checkpoints.len(), 2);
        assert!(retained.checkpoints.contains_key(&retained.current_seq));
    }

    #[test]
    fn retention_after_100_revisions_prunes_old_files_and_keeps_current() {
        const MAX_HISTORY: usize = 100;

        let dir = tempfile::tempdir().unwrap();
        let mut manifest = Manifest {
            session_id: "s1".into(),
            revision_seq: 0,
            current_seq: 0,
            dirty_revision: None,
            checkpoints: BTreeMap::new(),
            operation_logs: BTreeMap::new(),
            retained_revision_ids: Vec::new(),
        };
        let mut all_entries = BTreeMap::new();

        for seq in 0..=105 {
            manifest = write_checkpoint(
                dir.path(),
                manifest,
                seq,
                if seq == 0 { "load" } else { "edit" },
                &format!("s1_{seq:06}"),
                &df!("a" => [seq as i64]).unwrap(),
            )
            .unwrap();
            all_entries.insert(seq, manifest.checkpoints[&seq].clone());
            manifest = apply_retention(dir.path(), manifest, MAX_HISTORY);
        }

        assert_eq!(manifest.checkpoints.len(), MAX_HISTORY);
        assert_eq!(manifest.current_seq, 105);
        assert!(manifest.checkpoints.contains_key(&105));
        for seq in 0..6 {
            assert!(
                !dir.path().join(&all_entries[&seq].file).exists(),
                "pruned checkpoint {seq} should be removed after manifest commit"
            );
        }
        for (seq, entry) in manifest.checkpoints.iter() {
            let checkpoint_path = dir.path().join(&entry.file);
            assert!(checkpoint_path.is_file());
            assert_eq!(*seq, entry.seq);
            let retained_frame = IpcReader::new(std::fs::File::open(checkpoint_path).unwrap())
                .finish()
                .unwrap();
            assert_eq!(
                retained_frame.column("a").unwrap().i64().unwrap().get(0),
                Some(*seq as i64),
                "retained checkpoint {seq} must keep its original revision data"
            );
        }
        let on_disk = read_manifest(&dir.path().join("s1.manifest.json")).unwrap();
        assert_eq!(on_disk.checkpoints.len(), MAX_HISTORY);
        assert_eq!(on_disk.current_seq, 105);
        assert_eq!(
            read_latest_checkpoint(dir.path(), &on_disk)
                .unwrap()
                .column("a")
                .unwrap()
                .i64()
                .unwrap()
                .get(0),
            Some(105)
        );
    }
}
