//! Lịch sử revision: undo/redo khôi phục đúng một thao tác.
//!
//! Mô hình: `snapshots[i]` là trạng thái **sau** thao tác i. `current_index`
//! trỏ tới thao tác hiện tại. Undo lùi một bước, redo tiến một bước. Mutation
//! mới cắt nhánh redo. Đây là mô hình đã kiểm chứng ở baseline patch Phase 0.

use std::sync::Arc;

use polars::prelude::DataFrame;

/// Một revision nhất quán.
#[derive(Debug, Clone)]
pub struct Revision {
    /// ID đơn điệu, không reset khi cắt nhánh redo hay retention.
    pub id: String,
    /// Loại thao tác tạo revision.
    pub operation: String,
    /// Bảng sau thao tác.
    pub frame: Arc<DataFrame>,
}

/// Lịch sử revision của một session.
#[derive(Debug)]
pub struct History {
    session_id: String,
    max_history: usize,
    seq: u64,
    revisions: Vec<Revision>,
    current_index: isize,
}

/// Kết quả một bước undo/redo.
#[derive(Debug)]
pub struct Step {
    /// Revision vừa rời khỏi (undo) hoặc vừa tới (redo).
    pub operation: String,
    /// Bảng cần khôi phục.
    pub frame: Arc<DataFrame>,
    /// ID revision hiện tại sau bước này.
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

    /// Ghi một revision mới sau thao tác thành công.
    ///
    /// Cắt nhánh redo nếu đang ở giữa lịch sử, rồi áp retention.
    pub fn push(&mut self, operation: impl Into<String>, frame: Arc<DataFrame>) -> String {
        let keep = (self.current_index + 1).max(0) as usize;
        self.revisions.truncate(keep);

        self.seq += 1;
        let id = format!("{}_{:06}", self.session_id, self.seq);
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
        id
    }

    /// Có thể undo không. Không undo được revision gốc (load).
    pub fn can_undo(&self) -> bool {
        self.current_index >= 1
    }

    /// Có thể redo không.
    pub fn can_redo(&self) -> bool {
        (self.current_index as usize) + 1 < self.revisions.len()
    }

    /// Lùi một bước. Trả `None` nếu không undo được.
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

    /// Tiến một bước. Trả `None` nếu không redo được.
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

    /// Revision hiện tại.
    pub fn current(&self) -> Option<&Revision> {
        if self.current_index < 0 {
            return None;
        }
        self.revisions.get(self.current_index as usize)
    }

    /// ID revision hiện tại.
    pub fn current_id(&self) -> Option<&str> {
        self.current().map(|r| r.id.as_str())
    }

    /// Số revision đang giữ.
    pub fn len(&self) -> usize {
        self.revisions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.revisions.is_empty()
    }

    /// Danh sách revision để hiển thị, mới nhất trước nếu `limit` giới hạn.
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

/// Bản xem một revision cho output MCP.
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
}
