//! Revision history: undo/redo restores exactly one operation.
//!
//! Model: `snapshots[i]` is the state **after** operation i. `current_index`
//! points to the current operation. Undo steps back one, redo steps forward one.
//! A new mutation cuts the redo branch. This is the model validated in the
//! Phase 0 baseline patch.
//!
//! Checkpoint persistence lives in the `checkpoint` submodule.

pub mod checkpoint;
pub mod operation;

use std::sync::Arc;

use polars::prelude::DataFrame;

/// A consistent revision.
#[derive(Debug, Clone)]
pub struct Revision {
    /// Monotonic ID, not reset when cutting the redo branch or on retention.
    pub id: String,
    /// Operation type that created the revision.
    pub operation: String,
    /// Frame after the operation.
    pub frame: Arc<DataFrame>,
}

/// Revision history of one session.
#[derive(Debug)]
pub struct History {
    session_id: String,
    max_history: usize,
    seq: u64,
    revisions: Vec<Revision>,
    current_index: isize,
}

/// Result of one undo/redo step.
#[derive(Debug)]
pub struct Step {
    /// Revision just left (undo) or just reached (redo).
    pub operation: String,
    /// Frame to restore.
    pub frame: Arc<DataFrame>,
    /// Current revision ID after this step.
    pub revision_id: String,
}

impl History {
    pub fn new(session_id: impl Into<String>, max_history: usize) -> Self {
        Self {
            session_id: session_id.into(),
            max_history: max_history.max(1),
            seq: 0,
            revisions: Vec::new(),
            current_index: -1,
        }
    }

    /// Record a new revision after a successful operation.
    ///
    /// Cuts the redo branch if in the middle of history, then applies retention.
    pub fn push(&mut self, operation: impl Into<String>, frame: Arc<DataFrame>) -> String {
        self.seq += 1;
        let id = format!("{}_{:06}", self.session_id, self.seq);
        self.push_with_id(id.clone(), operation, frame);
        id
    }

    /// Restore a persisted revision while preserving its stable ID.
    pub fn push_with_id(
        &mut self,
        id: String,
        operation: impl Into<String>,
        frame: Arc<DataFrame>,
    ) {
        let keep = (self.current_index + 1).max(0) as usize;
        self.revisions.truncate(keep);
        if let Some(suffix) = id.rsplit('_').next().and_then(|s| s.parse::<u64>().ok()) {
            self.seq = self.seq.max(suffix);
        }
        self.revisions.push(Revision {
            id: id.clone(),
            operation: operation.into(),
            frame,
        });
        self.current_index += 1;

        while self.revisions.len() > self.max_history {
            self.revisions.remove(0);
            self.current_index -= 1;
        }
    }

    pub fn next_revision_id(&self) -> String {
        format!("{}_{:06}", self.session_id, self.seq + 1)
    }

    pub fn contains_revision(&self, id: &str) -> bool {
        self.revisions.iter().any(|revision| revision.id == id)
    }

    pub fn current_branch_ids(&self) -> Vec<String> {
        if self.current_index < 0 {
            return Vec::new();
        }
        self.revisions[..=self.current_index as usize]
            .iter()
            .map(|revision| revision.id.clone())
            .collect()
    }

    pub fn undo_target_id(&self) -> Option<&str> {
        self.can_undo()
            .then(|| {
                self.revisions
                    .get((self.current_index - 1) as usize)
                    .map(|r| r.id.as_str())
            })
            .flatten()
    }

    pub fn redo_target_id(&self) -> Option<&str> {
        self.can_redo()
            .then(|| {
                self.revisions
                    .get((self.current_index + 1) as usize)
                    .map(|r| r.id.as_str())
            })
            .flatten()
    }

    /// Whether undo is possible. The root revision (load) cannot be undone.
    pub fn can_undo(&self) -> bool {
        self.current_index >= 1
    }

    /// Whether redo is possible.
    pub fn can_redo(&self) -> bool {
        (self.current_index as usize) + 1 < self.revisions.len()
    }

    /// Step back one. Returns `None` if undo is not possible.
    pub fn undo(&mut self) -> Option<Step> {
        if !self.can_undo() {
            return None;
        }
        let left = self.revisions[self.current_index as usize].clone();
        self.current_index -= 1;
        let target = &self.revisions[self.current_index as usize];
        Some(Step {
            operation: left.operation,
            frame: target.frame.clone(),
            revision_id: target.id.clone(),
        })
    }

    /// Step forward one. Returns `None` if redo is not possible.
    pub fn redo(&mut self) -> Option<Step> {
        if !self.can_redo() {
            return None;
        }
        self.current_index += 1;
        let target = &self.revisions[self.current_index as usize];
        Some(Step {
            operation: target.operation.clone(),
            frame: target.frame.clone(),
            revision_id: target.id.clone(),
        })
    }

    /// Current revision.
    pub fn current(&self) -> Option<&Revision> {
        if self.current_index < 0 {
            return None;
        }
        self.revisions.get(self.current_index as usize)
    }

    /// Restore the cursor to the revision with `id`. Returns the frame to restore
    /// and the target revision ID, or `None` if no such revision is held.
    ///
    /// Restore is a `U` operation: it does not create a revision and does not cut
    /// the redo branch (behavior contract §2.7).
    pub fn restore(&mut self, id: &str) -> Option<Step> {
        let idx = self.revisions.iter().position(|r| r.id == id)?;
        self.current_index = idx as isize;
        let target = &self.revisions[idx];
        Some(Step {
            operation: target.operation.clone(),
            frame: target.frame.clone(),
            revision_id: target.id.clone(),
        })
    }

    /// Clear undo/redo while keeping the current frame as the hidden anchor for
    /// the next edit (behavior contract §7.11). Returns the anchor frame, if any.
    pub fn clear(&mut self) -> Option<Arc<DataFrame>> {
        let anchor = self.current().map(|r| r.frame.clone());
        self.revisions.clear();
        self.current_index = -1;
        if let Some(frame) = &anchor {
            // Keep a hidden baseline revision so the first undo after clear returns
            // to the pre-clear state.
            self.seq += 1;
            let id = format!("{}_{:06}", self.session_id, self.seq);
            self.revisions.push(Revision {
                id,
                operation: "clear_baseline".to_string(),
                frame: frame.clone(),
            });
            self.current_index = 0;
        }
        anchor
    }

    /// Current revision ID.
    pub fn current_id(&self) -> Option<&str> {
        self.current().map(|r| r.id.as_str())
    }

    /// Number of revisions held.
    pub fn len(&self) -> usize {
        self.revisions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.revisions.is_empty()
    }

    /// Revision list for display, newest first when `limit` is set.
    pub fn list(&self, limit: Option<usize>) -> Vec<RevisionView> {
        let start = match limit {
            Some(n) => self.revisions.len().saturating_sub(n),
            None => 0,
        };
        self.revisions[start..]
            .iter()
            .enumerate()
            .map(|(offset, r)| RevisionView {
                id: r.id.clone(),
                operation: r.operation.clone(),
                index: start + offset,
                is_current: (start + offset) as isize == self.current_index,
            })
            .collect()
    }
}

/// View of one revision for MCP output.
#[derive(Debug, Clone, serde::Serialize, schemars::JsonSchema)]
pub struct RevisionView {
    pub id: String,
    pub operation: String,
    pub index: usize,
    pub is_current: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use polars::prelude::*;

    fn frame(n: usize) -> Arc<DataFrame> {
        Arc::new(df!("a" => (0..n as i64).collect::<Vec<_>>()).unwrap())
    }

    #[test]
    fn undo_restores_exactly_one_step() {
        let mut h = History::new("s", 100);
        h.push("load", frame(5));
        h.push("filter", frame(4));
        h.push("filter", frame(3));

        let step = h.undo().expect("undo");
        assert_eq!(step.frame.height(), 4, "undo một bước phải về 4 dòng");
        let step = h.undo().expect("undo");
        assert_eq!(step.frame.height(), 5, "undo hai bước phải về 5 dòng");
    }

    #[test]
    fn cannot_undo_past_load() {
        let mut h = History::new("s", 100);
        h.push("load", frame(5));
        assert!(!h.can_undo());
        assert!(h.undo().is_none());
    }

    #[test]
    fn redo_restores_post_operation_state() {
        let mut h = History::new("s", 100);
        h.push("load", frame(5));
        h.push("filter", frame(4));
        h.undo();
        let step = h.redo().expect("redo");
        assert_eq!(step.frame.height(), 4, "redo phải về trạng thái sau filter");
    }

    #[test]
    fn new_mutation_cuts_redo_branch() {
        let mut h = History::new("s", 100);
        h.push("load", frame(5));
        h.push("filter", frame(4));
        h.undo();
        assert!(h.can_redo());
        h.push("sort", frame(2));
        assert!(!h.can_redo(), "mutation mới phải cắt nhánh redo");
    }

    #[test]
    fn retention_keeps_ids_unique() {
        let mut h = History::new("s", 3);
        for i in 0..10 {
            h.push(format!("op{i}"), frame(i));
        }
        assert_eq!(h.len(), 3);
        let ids: Vec<String> = h.list(None).into_iter().map(|r| r.id).collect();
        let unique: std::collections::HashSet<_> = ids.iter().collect();
        assert_eq!(ids.len(), unique.len(), "ID phải duy nhất sau retention");
    }

    #[test]
    fn restore_moves_cursor_without_cutting_redo() {
        let mut h = History::new("s", 100);
        h.push("load", frame(5));
        let id2 = h.push("filter", frame(4));
        h.push("sort", frame(3));
        // Restore to the middle revision.
        let step = h.restore(&id2).expect("restore");
        assert_eq!(step.frame.height(), 4);
        // Redo branch is preserved: can still redo to the sort revision.
        assert!(h.can_redo(), "restore không được cắt nhánh redo");
        let step = h.redo().expect("redo");
        assert_eq!(step.frame.height(), 3);
    }

    #[test]
    fn restore_unknown_id_returns_none() {
        let mut h = History::new("s", 100);
        h.push("load", frame(5));
        assert!(h.restore("nope").is_none());
    }

    #[test]
    fn clear_keeps_frame_as_anchor() {
        let mut h = History::new("s", 100);
        h.push("load", frame(5));
        h.push("filter", frame(4));
        let anchor = h.clear().expect("anchor");
        assert_eq!(anchor.height(), 4, "clear giữ bảng hiện tại");
        // The hidden baseline is the anchor; a new mutation then undo returns to it.
        h.push("sort", frame(2));
        let step = h.undo().expect("undo sau clear");
        assert_eq!(step.frame.height(), 4, "undo sau clear về mốc ẩn");
    }
}
