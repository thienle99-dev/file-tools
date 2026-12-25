//! CSV use case: mutation → history → auto-save.
//!
//! Every mutation goes through `commit` to keep revision, history and
//! auto-save consistent. Reads and exports also go through the service to get
//! a consistent revision.

mod export;
mod history;
mod persistence;
mod session;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use polars::prelude::DataFrame;

use crate::error::Error;
use crate::features::csv::history::checkpoint as cp;
use crate::features::csv::session::manager::{Session, SessionError, SessionManager};
use crate::shared::file_io::write_coordinator::{
    Fingerprint, OwnerId, WriteCoordinator, WriteTiming,
};

tokio::task_local! {
    /// Cancellation token of the MCP request currently being handled.
    ///
    /// The tool dispatcher enters this scope for every `tools/call`, so a
    /// mutation can stop at a safe point when the client sends
    /// `notifications/cancelled`. Direct service calls (tests, benchmarks) run
    /// outside the scope and are never treated as cancelled.
    pub static REQUEST_CANCELLATION: tokio_util::sync::CancellationToken;
}

/// True when the MCP request currently being handled has been cancelled.
///
/// Cancellation is cooperative: it is only observed before a mutation commits.
/// Once the commit block starts it runs to completion, so a cancellation that
/// arrives after the commit never rolls the revision back.
pub fn request_cancelled() -> bool {
    REQUEST_CANCELLATION
        .try_with(|ct| ct.is_cancelled())
        .unwrap_or(false)
}

/// CSV service error.
#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error(transparent)]
    Io(#[from] Error),
    #[error("column_not_found: {0}")]
    ColumnNotFound(String),
    #[error("empty_dataframe")]
    EmptyDataFrame,
    #[error("unsupported_expression: {0}")]
    UnsupportedExpression(String),
    #[error("duplicate_column_names: {0:?}")]
    DuplicateColumnNames(Vec<String>),
    #[error("format_mismatch: {0}")]
    FormatMismatch(String),
    #[error("file_too_large: vượt trần {0} byte")]
    FileTooLarge(u64),
    #[error("checkpoint_durability_uncertain: {0}")]
    CheckpointDurabilityUncertain(String),
    #[error("no_operations_to_undo")]
    NoUndo,
    #[error("no_operations_to_redo")]
    NoRedo,
    #[error("cancelled")]
    Cancelled,
    #[error("invalid_key: {0}")]
    InvalidKey(String),
    #[error("duplicate_key: {0}")]
    DuplicateKey(String),
    #[error("key_not_found: {0}")]
    KeyNotFound(String),
    #[error("unsupported_format: {0}")]
    UnsupportedFormat(String),
    #[error("invalid_jsonl: {0}")]
    InvalidJsonl(String),
    #[error("unsupported_jsonl_value: {0}")]
    UnsupportedJsonlValue(String),
    #[error("invalid_parquet: {0}")]
    InvalidParquet(String),
    #[error("unsupported_parquet_dtype: {0}")]
    UnsupportedParquetDtype(String),
    #[error("invalid_join_type: {0}")]
    InvalidJoinType(String),
    #[error("invalid_pivot: {0}")]
    InvalidPivot(String),
    #[error("result_too_large: {0}")]
    ResultTooLarge(String),
    #[error("unsupported_encoding: {0}")]
    UnsupportedEncoding(String),
    #[error("encoding_bom_required: {0}")]
    EncodingBomRequired(String),
    #[error("invalid_encoding: {0}")]
    InvalidEncoding(String),
    #[error("decode_error: {0}")]
    DecodeError(String),
    #[error("memory_budget_exceeded: {0}")]
    MemoryBudgetExceeded(String),
    #[error("engine: {0}")]
    Engine(String),
    #[error("invalid_sql: {0}")]
    InvalidSql(String),
    #[error("unknown_table: {0}")]
    UnknownTable(String),
    #[error("forbidden_sql: {0}")]
    ForbiddenSql(String),
}

impl ServiceError {
    /// Stable error code for MCP responses.
    pub fn code(&self) -> &'static str {
        match self {
            ServiceError::Session(SessionError::InvalidSession(_)) => {
                crate::error::codes::INVALID_SESSION
            }
            ServiceError::Session(SessionError::QuotaExceeded(_)) => "session_quota_exceeded",
            ServiceError::Io(e) => e.code(),
            ServiceError::ColumnNotFound(_) => crate::error::codes::COLUMN_NOT_FOUND,
            ServiceError::EmptyDataFrame => crate::error::codes::EMPTY_DATAFRAME,
            ServiceError::UnsupportedExpression(_) => crate::error::codes::UNSUPPORTED_EXPRESSION,
            ServiceError::DuplicateColumnNames(_) => crate::error::codes::DUPLICATE_COLUMN_NAMES,
            ServiceError::FormatMismatch(_) => crate::error::codes::FORMAT_MISMATCH,
            ServiceError::FileTooLarge(_) => "file_too_large",
            ServiceError::CheckpointDurabilityUncertain(_) => "checkpoint_durability_uncertain",
            ServiceError::NoUndo => crate::error::codes::NO_OPERATIONS_TO_UNDO,
            ServiceError::NoRedo => crate::error::codes::NO_OPERATIONS_TO_REDO,
            ServiceError::Cancelled => crate::error::codes::CANCELLED,
            ServiceError::InvalidKey(_) => crate::error::codes::INVALID_KEY,
            ServiceError::DuplicateKey(_) => crate::error::codes::DUPLICATE_KEY,
            ServiceError::KeyNotFound(_) => crate::error::codes::KEY_NOT_FOUND,
            ServiceError::UnsupportedFormat(_) => crate::error::codes::UNSUPPORTED_FORMAT,
            ServiceError::InvalidJsonl(_) => crate::error::codes::INVALID_JSONL,
            ServiceError::UnsupportedJsonlValue(_) => crate::error::codes::UNSUPPORTED_JSONL_VALUE,
            ServiceError::InvalidParquet(_) => crate::error::codes::INVALID_PARQUET,
            ServiceError::UnsupportedParquetDtype(_) => {
                crate::error::codes::UNSUPPORTED_PARQUET_DTYPE
            }
            ServiceError::InvalidJoinType(_) => crate::error::codes::INVALID_JOIN_TYPE,
            ServiceError::InvalidPivot(_) => crate::error::codes::INVALID_PIVOT,
            ServiceError::ResultTooLarge(_) => crate::error::codes::RESULT_TOO_LARGE,
            ServiceError::UnsupportedEncoding(_) => crate::error::codes::UNSUPPORTED_ENCODING,
            ServiceError::EncodingBomRequired(_) => crate::error::codes::ENCODING_BOM_REQUIRED,
            ServiceError::InvalidEncoding(_) => crate::error::codes::INVALID_ENCODING,
            ServiceError::DecodeError(_) => crate::error::codes::DECODE_ERROR,
            ServiceError::MemoryBudgetExceeded(_) => crate::error::codes::MEMORY_BUDGET_EXCEEDED,
            ServiceError::Engine(_) => "engine_error",
            ServiceError::InvalidSql(_) => "invalid_sql",
            ServiceError::UnknownTable(_) => "unknown_table",
            ServiceError::ForbiddenSql(_) => "forbidden_sql",
        }
    }
}

/// Result of a committed mutation.
#[derive(Debug, Clone)]
pub struct CommitResult {
    pub revision_id: String,
    pub rows: usize,
    pub columns: usize,
    /// Save status if auto-save is enabled.
    pub save: Option<SaveStatus>,
}

/// Save status after a mutation.
#[derive(Debug, Clone)]
pub struct SaveStatus {
    pub success: bool,
    pub dirty: bool,
    pub error: Option<String>,
    pub code: Option<String>,
    /// Internal timing breakdown; adapters do not expose this to MCP clients.
    pub write_timing: Option<WriteTiming>,
}

/// Internal breakdown for CSV load benchmarks.
#[derive(Debug, Clone, Default)]
pub struct LoadTiming {
    pub session: Duration,
    pub fingerprint: Duration,
}

struct CheckpointSnapshot<'a> {
    seq: u64,
    operation: &'a str,
    revision_id: &'a str,
    dirty_revision: Option<u64>,
    retained_revision_ids: &'a [String],
    reset_history: bool,
    frame: &'a DataFrame,
    parent_revision_id: &'a str,
    persisted_operation: Option<&'a cp::PersistedOperation>,
}

/// Service CSV.
#[derive(Debug)]
pub struct CsvService {
    sessions: Arc<SessionManager>,
    coordinator: Arc<WriteCoordinator>,
}

impl CsvService {
    pub fn new(sessions: Arc<SessionManager>, coordinator: Arc<WriteCoordinator>) -> Self {
        Self {
            sessions,
            coordinator,
        }
    }

    pub fn sessions(&self) -> &Arc<SessionManager> {
        &self.sessions
    }
}

#[cfg(test)]
mod tests {
    use super::export::{
        render_html, render_markdown, validate_excel_dimensions, write_excel, Utf16CsvWriter,
        Utf16Endian,
    };
    use super::*;
    use crate::features::csv::session::manager::SessionManager;
    use polars::prelude::*;

    fn service() -> (CsvService, Arc<SessionManager>) {
        let coord = Arc::new(WriteCoordinator::new());
        let sessions = Arc::new(SessionManager::new(10, 60, 100, coord.clone()));
        (CsvService::new(sessions.clone(), coord), sessions)
    }

    fn frame(vals: &[i64]) -> DataFrame {
        df!("a" => vals.to_vec()).unwrap()
    }

    // Match the production runtime and keep the regression meaningful: with one
    // worker, Tokio must hand off tasks while Polars enters block_in_place.
    #[tokio::test(flavor = "multi_thread", worker_threads = 1)]
    async fn slow_mutation_does_not_block_other_session_on_async_executor() {
        let (service, sessions) = service();
        let service = Arc::new(service);
        let slow_id = sessions.create().await.unwrap();
        let fast_id = sessions.create().await.unwrap();
        service.load(&slow_id, frame(&[1]), None).await.unwrap();
        service.load(&fast_id, frame(&[2]), None).await.unwrap();

        let slow_service = service.clone();
        let slow = tokio::spawn(async move {
            slow_service
                .commit(&slow_id, "slow", move |current| {
                    std::thread::sleep(std::time::Duration::from_millis(500));
                    Ok(current.clone())
                })
                .await
        });

        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        let fast_commit = tokio::time::timeout(
            std::time::Duration::from_millis(300),
            service.commit(&fast_id, "fast", |current| Ok(current.clone())),
        )
        .await;
        assert!(
            fast_commit.is_ok(),
            "another session should progress while Polars work blocks"
        );
        fast_commit.unwrap().unwrap();
        slow.await.unwrap().unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn cancelled_before_commit_leaves_session_unchanged() {
        let (service, sessions) = service();
        let id = sessions.create().await.unwrap();
        service.load(&id, frame(&[1, 2]), None).await.unwrap();
        let before = service.frame(&id).await.unwrap();

        let ct = tokio_util::sync::CancellationToken::new();
        ct.cancel();
        let result = REQUEST_CANCELLATION
            .scope(ct, service.commit(&id, "add_one", |df| Ok(df.clone())))
            .await;

        assert!(matches!(result, Err(ServiceError::Cancelled)));
        assert_eq!(before, service.frame(&id).await.unwrap());
        let handle = sessions.get(&id).await.unwrap();
        let session = handle.read().await;
        assert_eq!(session.history.len(), 1, "only the load revision");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn cancelled_during_apply_leaves_session_unchanged() {
        let (service, sessions) = service();
        let id = sessions.create().await.unwrap();
        service.load(&id, frame(&[1]), None).await.unwrap();
        let before = service.frame(&id).await.unwrap();

        let ct = tokio_util::sync::CancellationToken::new();
        let cancel_from_engine = ct.clone();
        let result = REQUEST_CANCELLATION
            .scope(
                ct,
                service.commit(&id, "add_one", move |df| {
                    // The client cancels while the engine is still working.
                    cancel_from_engine.cancel();
                    Ok(df.clone())
                }),
            )
            .await;

        assert!(matches!(result, Err(ServiceError::Cancelled)));
        assert_eq!(before, service.frame(&id).await.unwrap());
        let handle = sessions.get(&id).await.unwrap();
        let session = handle.read().await;
        assert_eq!(session.history.len(), 1, "only the load revision");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn cancellation_after_commit_does_not_roll_back() {
        let (service, sessions) = service();
        let id = sessions.create().await.unwrap();
        service.load(&id, frame(&[1]), None).await.unwrap();

        let ct = tokio_util::sync::CancellationToken::new();
        let result = REQUEST_CANCELLATION
            .scope(
                ct.clone(),
                service.commit(&id, "add_one", |df| {
                    let values: Vec<i64> = df
                        .column("a")
                        .unwrap()
                        .i64()
                        .unwrap()
                        .into_no_null_iter()
                        .map(|value| value + 1)
                        .collect();
                    let mut next = df.clone();
                    next.with_column(Series::new("a".into(), values).into())
                        .unwrap();
                    Ok(next)
                }),
            )
            .await
            .unwrap();

        // A cancellation that arrives after the commit is too late: the
        // revision stays durable and is visible in history.
        ct.cancel();
        assert_eq!(result.rows, 1);
        let handle = sessions.get(&id).await.unwrap();
        let session = handle.read().await;
        assert_eq!(session.history.len(), 2, "load + committed mutation");
        assert_eq!(
            session
                .frame()
                .unwrap()
                .column("a")
                .unwrap()
                .i64()
                .unwrap()
                .get(0),
            Some(2)
        );
    }

    #[test]
    fn utf16_writer_handles_utf8_sequences_split_across_chunks() {
        use std::io::Write;

        let text = "Hà Nội 🐈";
        let source = text.as_bytes();
        let mut output = Vec::new();
        let mut writer = Utf16CsvWriter::new(&mut output, Utf16Endian::Little, false).unwrap();
        writer.write_all(&source[..2]).unwrap();
        writer.write_all(&source[2..7]).unwrap();
        writer.write_all(&source[7..]).unwrap();
        writer.finish().unwrap();

        let units: Vec<u16> = output
            .as_chunks::<2>()
            .0
            .iter()
            .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
            .collect();
        assert_eq!(String::from_utf16(&units).unwrap(), text);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn export_csv_supports_utf16_endians_and_bom_contract() {
        let (svc, _) = service();
        let id = svc.sessions().create().await.unwrap();
        let data = df!("city" => ["Hà Nội 🐈"]).unwrap();
        svc.load(&id, data, None).await.unwrap();
        let dir = tempfile::tempdir().unwrap();

        for (encoding, endian, bom) in [
            ("utf-16-le", Utf16Endian::Little, false),
            ("utf-16-be", Utf16Endian::Big, false),
            (
                "utf-16",
                if cfg!(target_endian = "little") {
                    Utf16Endian::Little
                } else {
                    Utf16Endian::Big
                },
                true,
            ),
        ] {
            let path = dir.path().join(format!("{encoding}.csv"));
            svc.export_with_encoding(&id, &path, "csv", encoding)
                .await
                .unwrap();
            let bytes = std::fs::read(path).unwrap();
            let payload = if bom {
                if matches!(endian, Utf16Endian::Little) {
                    assert!(bytes.starts_with(&[0xff, 0xfe]));
                } else {
                    assert!(bytes.starts_with(&[0xfe, 0xff]));
                }
                &bytes[2..]
            } else {
                assert!(!bytes.starts_with(&[0xff, 0xfe]) && !bytes.starts_with(&[0xfe, 0xff]));
                &bytes[..]
            };
            let units: Vec<u16> = payload
                .as_chunks::<2>()
                .0
                .iter()
                .map(|chunk| match endian {
                    Utf16Endian::Little => u16::from_le_bytes([chunk[0], chunk[1]]),
                    Utf16Endian::Big => u16::from_be_bytes([chunk[0], chunk[1]]),
                })
                .collect();
            assert!(String::from_utf16(&units).unwrap().contains("Hà Nội 🐈"));
        }

        let json_path = dir.path().join("unsupported-encoding.json");
        assert!(svc
            .export_with_encoding(&id, &json_path, "json", "utf-16-le")
            .await
            .is_err());
        assert!(!json_path.exists());
    }

    #[test]
    fn excel_export_preserves_common_cell_types_and_nulls() {
        use std::io::{Read, Seek, SeekFrom};

        let frame = df!(
            "integer" => [42i64, 9_007_199_254_740_993i64],
            "float" => [1.5f64, f64::INFINITY],
            "boolean" => [true, false],
            "text" => ["alpha", "beta"],
            "nullable" => [Some(7i64), None]
        )
        .unwrap();
        let mut file = tempfile::tempfile().unwrap();
        write_excel(&frame, &mut file).unwrap();
        file.seek(SeekFrom::Start(0)).unwrap();

        let mut archive = ::zip::ZipArchive::new(file).unwrap();
        let mut worksheet = String::new();
        archive
            .by_name("xl/worksheets/sheet1.xml")
            .unwrap()
            .read_to_string(&mut worksheet)
            .unwrap();
        let mut strings = String::new();
        if let Ok(mut shared_strings) = archive.by_name("xl/sharedStrings.xml") {
            shared_strings.read_to_string(&mut strings).unwrap();
        }
        let contents = format!("{worksheet}{strings}");

        assert!(worksheet.contains("<v>42</v>"));
        assert!(worksheet.contains("<v>1.5</v>"));
        assert!(
            worksheet.contains("t=\"b\""),
            "boolean cell should retain boolean type"
        );
        assert!(contents.contains("alpha") && contents.contains("beta"));
        assert!(contents.contains("9007199254740993"));
        assert!(
            !worksheet.contains("r=\"B3\""),
            "infinity should become an empty cell"
        );
        assert!(
            !worksheet.contains("r=\"E3\""),
            "null should become an empty cell"
        );
    }

    #[test]
    fn excel_export_checks_worksheet_bounds_without_allocating_large_frames() {
        assert!(validate_excel_dimensions(1_048_575, 16_384).is_ok());
        assert!(validate_excel_dimensions(1_048_576, 1).is_err());
        assert!(validate_excel_dimensions(1, 16_385).is_err());
    }

    /// Giữ dòng có `a > threshold`, dùng mask boolean của cột.
    fn gt_filter(df: &DataFrame, threshold: i64) -> Result<DataFrame, ServiceError> {
        let ca = df
            .column("a")
            .map_err(|_| ServiceError::ColumnNotFound("a".into()))?
            .i64()
            .map_err(|e| ServiceError::Engine(e.to_string()))?;
        let mask = ca.gt(threshold);
        df.filter(&mask)
            .map_err(|e| ServiceError::Engine(e.to_string()))
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn load_then_commit_creates_revisions() {
        let (svc, _) = service();
        let id = svc.sessions().create().await.unwrap();
        svc.load(&id, frame(&[1, 2, 3]), None).await.unwrap();

        let r = svc
            .commit(&id, "filter", |df| gt_filter(df, 1))
            .await
            .unwrap();
        assert_eq!(r.rows, 2);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn uncertain_manifest_is_reconciled_before_another_mutation() {
        let (svc, sessions) = service();
        let id = sessions.create().await.unwrap();
        let loaded = svc.load(&id, frame(&[1]), None).await.unwrap();
        let original = svc.frame(&id).await.unwrap();
        let increment = |df: &DataFrame, by: i64| {
            let values: Vec<i64> = df
                .column("a")
                .unwrap()
                .i64()
                .unwrap()
                .into_no_null_iter()
                .map(|value| value + by)
                .collect();
            let mut next = df.clone();
            next.with_column(Series::new("a".into(), values).into())
                .unwrap();
            Ok(next)
        };
        svc.commit(&id, "add_ten", move |df| increment(df, 10))
            .await
            .unwrap();

        // Simulate RAM still holding the prior revision after a manifest
        // replacement became visible but its directory sync returned an error.
        let handle = sessions.get(&id).await.unwrap();
        {
            let mut session = handle.write().await;
            let mut old_history =
                crate::features::csv::history::History::new(&id, session.state.max_history);
            old_history.push_with_id(loaded.revision_id, "load", original.clone());
            session.history = old_history;
            session.state.revision_seq = 0;
            session.state.current = Some(crate::features::csv::session::state::Revision {
                seq: 0,
                operation: "load".into(),
                frame: original,
            });
            session.state.checkpoint_durability_uncertain = true;
        }

        svc.commit(&id, "add_one", move |df| increment(df, 1))
            .await
            .unwrap();
        assert_eq!(
            svc.frame(&id)
                .await
                .unwrap()
                .column("a")
                .unwrap()
                .i64()
                .unwrap()
                .get(0),
            Some(12),
            "the next mutation must start from the visible committed frame"
        );
        let session = handle.read().await;
        assert!(!session.state.checkpoint_durability_uncertain);
        assert_eq!(session.history.len(), 3);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn undo_restores_exactly_one_step() {
        let (svc, _) = service();
        let id = svc.sessions().create().await.unwrap();
        svc.load(&id, frame(&[1, 2, 3, 4]), None).await.unwrap();
        svc.commit(&id, "filter", |df| gt_filter(df, 1))
            .await
            .unwrap();
        svc.commit(&id, "filter", |df| gt_filter(df, 2))
            .await
            .unwrap();

        let r = svc.undo(&id).await.unwrap();
        assert_eq!(r.rows, 3, "undo một bước phải về 3 dòng");
        let r = svc.undo(&id).await.unwrap();
        assert_eq!(r.rows, 4, "undo hai bước phải về 4 dòng");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn redo_branch_is_cleared_by_new_mutation() {
        let (svc, _) = service();
        let id = svc.sessions().create().await.unwrap();
        svc.load(&id, frame(&[1, 2, 3, 4]), None).await.unwrap();
        svc.commit(&id, "filter", |df| gt_filter(df, 1))
            .await
            .unwrap();
        svc.commit(&id, "filter", |df| gt_filter(df, 2))
            .await
            .unwrap();

        // Undo once, then mutate: the undone step must not stay redoable.
        svc.undo(&id).await.unwrap();
        svc.commit(&id, "filter", |df| gt_filter(df, 0))
            .await
            .unwrap();
        let err = svc.redo(&id).await.unwrap_err();
        assert!(
            matches!(err, ServiceError::NoRedo),
            "redo sau mutation mới phải là NoRedo, nhận {err:?}"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn concurrent_mutations_on_one_session_serialize() {
        let (svc, _) = service();
        let svc = Arc::new(svc);
        let id = svc.sessions().create().await.unwrap();
        svc.load(&id, frame(&[1, 2, 3, 4]), None).await.unwrap();

        // Two mutations race on the same session; the per-session lock must
        // serialize them so both land in history and neither is lost.
        let first = {
            let svc = svc.clone();
            let id = id.clone();
            tokio::spawn(async move { svc.commit(&id, "filter", |df| gt_filter(df, 1)).await })
        };
        let second = {
            let svc = svc.clone();
            let id = id.clone();
            tokio::spawn(async move { svc.commit(&id, "filter", |df| gt_filter(df, 2)).await })
        };
        first.await.unwrap().unwrap();
        second.await.unwrap().unwrap();

        // Both commits are in history: undoing twice reaches the loaded frame,
        // whichever order the lock granted them.
        let first_undo = svc.undo(&id).await.unwrap();
        assert!(
            first_undo.rows == 2 || first_undo.rows == 3,
            "undo một bước phải về trạng thái trung gian: {}",
            first_undo.rows
        );
        let r = svc.undo(&id).await.unwrap();
        assert_eq!(r.rows, 4, "undo hai bước phải về 4 dòng: {}", r.rows);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn failed_apply_keeps_frame_and_history() {
        let (svc, _) = service();
        let id = svc.sessions().create().await.unwrap();
        svc.load(&id, frame(&[1, 2, 3]), None).await.unwrap();

        let err = svc
            .commit(&id, "bad", |_| {
                Err(ServiceError::ColumnNotFound("x".into()))
            })
            .await
            .unwrap_err();
        assert_eq!(err.code(), crate::error::codes::COLUMN_NOT_FOUND);

        let f = svc.frame(&id).await.unwrap();
        assert_eq!(f.height(), 3, "bảng phải giữ nguyên khi apply lỗi");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn save_writes_csv() {
        let (svc, _) = service();
        let id = svc.sessions().create().await.unwrap();
        svc.load(&id, frame(&[1, 2]), None).await.unwrap();

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.csv");
        svc.save(&id, &path).await.unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("a"), "phải có header: {text}");
        assert!(text.contains('1') && text.contains('2'));
    }

    #[test]
    fn render_html_escapes_and_tabulates() {
        let df = df!("a" => [1i64, 2], "b" => ["<x>", "y"]).unwrap();
        let html = render_html(&df);
        assert!(html.contains("<table"), "phải có table");
        assert!(html.contains("<th>a</th>") && html.contains("<th>b</th>"));
        assert!(html.contains("&lt;x&gt;"), "phải escape HTML: {html}");
    }

    #[test]
    fn render_markdown_has_header_and_separator() {
        let df = df!("a" => [1i64, 2], "b" => ["x|y", "z"]).unwrap();
        let md = render_markdown(&df);
        let lines: Vec<&str> = md.lines().collect();
        assert_eq!(lines[0], "| a | b |");
        assert_eq!(lines[1], "| --- | --- |");
        assert!(md.contains("x\\|y"), "phải escape pipe: {md}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn export_html_and_markdown_write_files() {
        let (svc, _) = service();
        let id = svc.sessions().create().await.unwrap();
        svc.load(&id, frame(&[1, 2]), None).await.unwrap();
        let dir = tempfile::tempdir().unwrap();

        let html = dir.path().join("out.html");
        svc.export(&id, &html, "html").await.unwrap();
        assert!(std::fs::read_to_string(&html).unwrap().contains("<table"));

        let md = dir.path().join("out.md");
        svc.export(&id, &md, "markdown").await.unwrap();
        assert!(std::fs::read_to_string(&md).unwrap().contains("| a |"));
    }
}
