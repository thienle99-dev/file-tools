//! DTO và schema cho tool CSV.
//!
//! Mỗi nhóm tool có struct tham số riêng, sinh JSON Schema qua `schemars`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Tham số rỗng.
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct EmptyParams {}

/// `load_csv`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct LoadCsvParams {
    /// Đường dẫn file CSV.
    pub file_path: String,
    /// Encoding file. Mặc định utf-8.
    #[serde(default)]
    pub encoding: Option<String>,
    /// Delimiter. Mặc định dấu phẩy.
    #[serde(default)]
    pub delimiter: Option<String>,
    /// Session đích. Bỏ trống để tạo session mới.
    #[serde(default)]
    pub session_id: Option<String>,
}

/// `load_csv_from_content`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct LoadContentParams {
    /// Nội dung CSV.
    pub content: String,
    /// Delimiter. Mặc định dấu phẩy.
    #[serde(default)]
    pub delimiter: Option<String>,
    /// Session đích.
    #[serde(default)]
    pub session_id: Option<String>,
    /// Dòng đầu là header. Mặc định true.
    #[serde(default = "default_true")]
    pub has_header: bool,
}

fn default_true() -> bool {
    true
}

/// `get_session_info`, `close_session`, `undo`, `redo`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct SessionIdParams {
    pub session_id: String,
}

/// Một điều kiện filter.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct FilterCondition {
    pub column: String,
    /// `==`, `!=`, `>`, `<`, `>=`, `<=`, `contains`, `starts_with`,
    /// `ends_with`, `in`, `not_in`, `is_null`, `not_null`.
    pub operator: String,
    /// Giá trị so sánh. Bỏ trống cho `is_null`/`not_null`.
    #[serde(default)]
    pub value: Option<serde_json::Value>,
}

/// `filter_rows`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct FilterRowsParams {
    pub session_id: String,
    pub conditions: Vec<FilterCondition>,
    /// `and` hoặc `or`. Mặc định `and`.
    #[serde(default = "default_and")]
    pub mode: String,
}

fn default_and() -> String {
    "and".to_string()
}

/// Một cột sort.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct SortSpec {
    pub column: String,
    #[serde(default = "default_true")]
    pub ascending: bool,
}

/// `sort_data`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct SortDataParams {
    pub session_id: String,
    pub columns: Vec<SortSpec>,
}

/// `group_by_aggregate`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct GroupByParams {
    pub session_id: String,
    pub group_by: Vec<String>,
    /// Ánh xạ cột → hàm aggregate (`count`, `sum`, `mean`, `min`, `max`).
    pub aggregations: std::collections::BTreeMap<String, String>,
}

/// `select_columns`, `remove_columns`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ColumnsParams {
    pub session_id: String,
    pub columns: Vec<String>,
}

/// `rename_columns`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct RenameColumnsParams {
    pub session_id: String,
    /// Ánh xạ tên cũ → tên mới.
    pub mapping: std::collections::BTreeMap<String, String>,
}

/// `add_column`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct AddColumnParams {
    pub session_id: String,
    pub name: String,
    /// Giá trị hằng cho mọi dòng.
    #[serde(default)]
    pub value: Option<serde_json::Value>,
    /// Công thức theo grammar đóng.
    #[serde(default)]
    pub formula: Option<String>,
}

/// `save_csv`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct SaveCsvParams {
    pub session_id: String,
    /// Đích ghi. Bỏ trống để ghi đè file nguồn của session.
    #[serde(default)]
    pub file_path: Option<String>,
}

/// `configure_auto_save`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ConfigureAutoSaveParams {
    pub session_id: String,
    /// Bật hay tắt. Mặc định tắt cho session mới.
    pub enabled: bool,
    /// `disabled`, `after_operation`, `periodic`, `hybrid`.
    #[serde(default)]
    pub mode: Option<String>,
    /// `overwrite`, `backup`, `versioned`, `custom`.
    #[serde(default)]
    pub strategy: Option<String>,
    /// Chu kỳ cho periodic/hybrid, tính bằng giây.
    #[serde(default)]
    pub interval_seconds: Option<u64>,
    /// Số bản backup/version giữ lại.
    #[serde(default)]
    pub max_backups: Option<usize>,
    /// Thư mục cho backup/versioned.
    #[serde(default)]
    pub backup_dir: Option<String>,
    /// Đích cho strategy custom.
    #[serde(default)]
    pub custom_path: Option<String>,
}

/// Kết quả `configure_auto_save` và `get_auto_save_status`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct AutoSaveStatusResult {
    pub success: bool,
    pub session_id: String,
    pub enabled: bool,
    pub mode: String,
    pub strategy: String,
    pub interval_seconds: u64,
    pub max_backups: usize,
    pub backup_dir: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_path: Option<String>,
    pub timer_running: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dirty_revision: Option<u64>,
}

/// Kết quả chung cho mutation.
#[derive(Debug, Serialize, JsonSchema)]
pub struct MutationResult {
    pub success: bool,
    pub session_id: String,
    pub revision_id: String,
    pub rows: usize,
    pub columns: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub save: Option<SaveInfo>,
}

/// Trạng thái lưu sau mutation.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SaveInfo {
    pub success: bool,
    pub dirty: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
}

/// Kết quả `load_csv`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LoadResult {
    pub success: bool,
    pub session_id: String,
    pub revision_id: String,
    pub rows: usize,
    pub columns: usize,
    pub column_names: Vec<String>,
    /// Tối đa 5 dòng đầu.
    pub preview: Vec<serde_json::Value>,
}

/// Thông tin session.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SessionInfoResult {
    pub success: bool,
    pub session_id: String,
    pub rows: usize,
    pub columns: usize,
    pub column_names: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    pub revisions: usize,
    pub can_undo: bool,
    pub can_redo: bool,
}

/// Kết quả `filter_rows`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct FilterResult {
    pub success: bool,
    pub session_id: String,
    pub revision_id: String,
    pub rows_before: usize,
    pub rows_after: usize,
    pub rows_filtered: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub save: Option<SaveInfo>,
}

/// Kết quả `group_by_aggregate`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct GroupResult {
    pub success: bool,
    pub session_id: String,
    pub revision_id: String,
    pub rows: usize,
    pub columns: Vec<String>,
    pub data: Vec<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub save: Option<SaveInfo>,
}

/// Kết quả `save_csv`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SaveResult {
    pub success: bool,
    pub session_id: String,
    pub file_path: String,
    pub bytes: u64,
}

/// Kết quả `get_history`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct HistoryResult {
    pub success: bool,
    pub session_id: String,
    pub revisions: Vec<crate::features::csv::history::RevisionView>,
}

/// Lỗi trả về cho client.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ErrorResult {
    pub success: bool,
    pub error: String,
    pub code: String,
}
