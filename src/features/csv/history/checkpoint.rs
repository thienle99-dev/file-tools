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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckpointEntry {
    pub seq: u64,
    pub operation: String,
    pub file: String,
    #[serde(default)]
    pub revision_id: String,
}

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

pub fn read_manifest(path: &Path) -> Option<Manifest> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
}

/// Atomic replacement with a unique same-directory temporary file.
pub fn write_manifest(path: &Path, manifest: &Manifest) -> std::io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| std::io::Error::other("manifest has no parent"))?;
    std::fs::create_dir_all(dir)?;
    let tmp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(tmp.as_file(), manifest)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| e.error)?;
    std::fs::File::open(dir)?.sync_all()
}

pub fn write_checkpoint(
    manifest_dir: &Path,
    mut manifest: Manifest,
    seq: u64,
    operation: &str,
    revision_id: &str,
    frame: &DataFrame,
) -> std::io::Result<Manifest> {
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
    if let Err(err) = write_manifest(&path, &manifest) {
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
    let mut history = History::new(session_id, max_history);
    for (seq, entry) in &manifest.checkpoints {
        if *seq != entry.seq {
            return None;
        }
        let file = std::fs::File::open(checkpoint_path(manifest_dir, session_id, entry)?).ok()?;
        let frame = IpcReader::new(file).finish().ok()?;
        if entry.revision_id.is_empty() {
            history.push(&entry.operation, std::sync::Arc::new(frame));
        } else {
            history.push_with_id(
                entry.revision_id.clone(),
                &entry.operation,
                std::sync::Arc::new(frame),
            );
        }
    }
    let current = manifest.checkpoints.get(&manifest.current_seq)?;
    let frame = IpcReader::new(
        std::fs::File::open(checkpoint_path(manifest_dir, session_id, current)?).ok()?,
    )
    .finish()
    .ok()?;
    let current_id = if current.revision_id.is_empty() {
        history.current_id()?.to_string()
    } else {
        current.revision_id.clone()
    };
    history.restore(&current_id)?;
    Some((history, frame, current.operation.clone()))
}

pub fn load_or_create_manifest(
    manifest_dir: &Path,
    session_id: &str,
    max_history: usize,
) -> Manifest {
    let Some(path) = manifest_path(manifest_dir, session_id) else {
        return Manifest {
            session_id: session_id.to_string(),
            revision_seq: 0,
            current_seq: 0,
            dirty_revision: None,
            checkpoints: BTreeMap::new(),
        };
    };
    if let Some(manifest) = read_manifest(&path)
        .filter(|m| m.session_id == session_id && is_safe_session_id(&m.session_id))
    {
        apply_retention(manifest_dir, manifest, max_history)
    } else {
        Manifest {
            session_id: session_id.to_string(),
            revision_seq: 0,
            current_seq: 0,
            dirty_revision: None,
            checkpoints: BTreeMap::new(),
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
    fn retention_keeps_current_checkpoint() {
        let dir = tempfile::tempdir().unwrap();
        let mut manifest = Manifest {
            session_id: "s1".into(),
            revision_seq: 0,
            current_seq: 0,
            dirty_revision: None,
            checkpoints: BTreeMap::new(),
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
}
