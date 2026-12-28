use schemars::JsonSchema;
use serde::Deserialize;

/// `load_csv`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct LoadCsvParams {
    /// CSV file path.
    pub file_path: String,
    /// File encoding. Defaults to utf-8.
    #[serde(default)]
    pub encoding: Option<String>,
    /// Delimiter. Defaults to comma.
    #[serde(default)]
    pub delimiter: Option<String>,
    /// Target session. Leave empty to create a new session.
    #[serde(default)]
    pub session_id: Option<String>,
}

/// `load_csv_from_content`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct LoadContentParams {
    /// CSV content.
    pub content: String,
    /// Delimiter. Defaults to comma.
    #[serde(default)]
    pub delimiter: Option<String>,
    /// Target session.
    #[serde(default)]
    pub session_id: Option<String>,
    /// First row is the header. Defaults to true.
    #[serde(default = "default_true")]
    pub has_header: bool,
}

/// `load_csv_from_url`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct LoadUrlParams {
    /// URL of the CSV to download.
    pub url: String,
    /// Delimiter. Defaults to comma.
    #[serde(default)]
    pub delimiter: Option<String>,
    /// Target session.
    #[serde(default)]
    pub session_id: Option<String>,
    /// Text encoding: `utf-8` (default), `utf-8-sig`, `utf-16`, `utf-16-le` or
    /// `utf-16-be`.
    #[serde(default)]
    pub encoding: Option<String>,
}

fn default_true() -> bool {
    true
}

/// `get_session_info`, `close_session`, `undo`, `redo`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct SessionIdParams {
    pub session_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PreviewDataParams {
    pub session_id: String,
    #[serde(default)]
    pub columns: Option<Vec<String>>,
    #[serde(default)]
    pub offset: Option<usize>,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub head_rows: Option<usize>,
    #[serde(default)]
    pub tail_rows: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetSchemaParams {
    pub session_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DescribeDataParams {
    pub session_id: String,
    #[serde(default)]
    pub max_rows: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetUniqueValuesParams {
    pub session_id: String,
    pub column: String,
    #[serde(default)]
    pub max_values: Option<usize>,
    #[serde(default)]
    pub include_frequency: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ProfileDataParams {
    pub session_id: String,
    /// Include a Pearson correlation matrix. Defaults to true.
    #[serde(default = "default_true")]
    pub include_correlations: bool,
    /// Include IQR outlier detection. Defaults to true.
    #[serde(default = "default_true")]
    pub include_outliers: bool,
    /// Rows sampled for per-column profiling. Defaults to 100000.
    #[serde(default)]
    pub max_rows: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ValidateSchemaParams {
    pub session_id: String,
    /// Mapping from column name to validation rules.
    pub schema: serde_json::Value,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CheckDataQualityParams {
    pub session_id: String,
    /// Optional subset of completeness, duplicates, uniqueness, data_types, outliers, consistency.
    #[serde(default)]
    pub rules: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FindAnomaliesParams {
    pub session_id: String,
    #[serde(default)]
    pub columns: Option<Vec<String>>,
    /// Finite sensitivity in [0, 1]. Defaults to 0.95.
    #[serde(default)]
    pub sensitivity: Option<f64>,
    /// Optional subset of statistical, pattern, and missing.
    #[serde(default)]
    pub methods: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetStatisticsParams {
    pub session_id: String,
    #[serde(default)]
    pub columns: Option<Vec<String>>,
    #[serde(default = "default_true")]
    pub include_percentiles: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetColumnStatisticsParams {
    pub session_id: String,
    pub column: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetCorrelationMatrixParams {
    pub session_id: String,
    #[serde(default = "default_pearson")]
    pub method: String,
    #[serde(default)]
    pub columns: Option<Vec<String>>,
    #[serde(default)]
    pub min_correlation: Option<f64>,
}

fn default_pearson() -> String {
    "pearson".into()
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetValueCountsParams {
    pub session_id: String,
    pub column: String,
    #[serde(default)]
    pub normalize: bool,
    #[serde(default = "default_true")]
    pub sort: bool,
    #[serde(default)]
    pub ascending: bool,
    #[serde(default)]
    pub top_n: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DetectOutliersParams {
    pub session_id: String,
    #[serde(default)]
    pub columns: Option<Vec<String>>,
    #[serde(default = "default_iqr")]
    pub method: String,
    #[serde(default = "default_outlier_threshold")]
    pub threshold: f64,
}

fn default_iqr() -> String {
    "iqr".into()
}
fn default_outlier_threshold() -> f64 {
    1.5
}

/// One filter condition.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct FilterCondition {
    pub column: String,
    /// `==`, `!=`, `>`, `<`, `>=`, `<=`, `contains`, `starts_with`,
    /// `ends_with`, `in`, `not_in`, `is_null`, `not_null`.
    pub operator: String,
    /// Comparison value. Leave empty for `is_null`/`not_null`.
    #[serde(default)]
    pub value: Option<serde_json::Value>,
}

/// `filter_rows`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct FilterRowsParams {
    pub session_id: String,
    pub conditions: Vec<FilterCondition>,
    /// `and` or `or`. Defaults to `and`.
    #[serde(default = "default_and")]
    pub mode: String,
}

fn default_and() -> String {
    "and".to_string()
}

/// One sort column.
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

/// `query_sql`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct QuerySqlParams {
    /// Alias → session id; each alias becomes a table the query can read.
    pub tables: std::collections::BTreeMap<String, String>,
    /// One read-only SELECT statement.
    pub query: String,
    /// Store the result in a new session. Defaults to false (preview only).
    #[serde(default)]
    pub create_session: Option<bool>,
    /// Write into an existing session instead of creating one.
    #[serde(default)]
    pub session_id: Option<String>,
    /// Row ceiling for the result; defaults to 100000, hard maximum 10000000.
    #[serde(default)]
    pub max_rows: Option<usize>,
    /// Rows in the returned preview; defaults to 20.
    #[serde(default)]
    pub preview_rows: Option<usize>,
}

/// `concat_sessions`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ConcatSessionsParams {
    /// Sessions to stack, in order.
    pub session_ids: Vec<String>,
    /// Write into an existing session instead of creating one.
    #[serde(default)]
    pub session_id: Option<String>,
    /// Fail on a column whose dtype differs instead of casting with a warning.
    #[serde(default)]
    pub strict_types: Option<bool>,
}

/// `unpivot_table`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct UnpivotTableParams {
    pub session_id: String,
    /// Columns that identify a row and repeat for every value column.
    pub id_columns: Vec<String>,
    /// Columns whose values become rows.
    pub value_columns: Vec<String>,
    /// Name of the column holding the source column name. Defaults to `variable`.
    #[serde(default)]
    pub variable_name: Option<String>,
    /// Name of the column holding the value. Defaults to `value`.
    #[serde(default)]
    pub value_name: Option<String>,
}

/// `transpose_data`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct TransposeDataParams {
    pub session_id: String,
    /// Column that receives the original column names. Defaults to `field`.
    #[serde(default)]
    pub keep_names_as: Option<String>,
}

/// `split_session`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct SplitSessionParams {
    pub session_id: String,
    /// Column whose distinct values become separate sessions.
    pub column: String,
}

/// `insert_rows`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct InsertRowsParams {
    pub session_id: String,
    /// Rows to insert; each maps a column name to a value.
    pub rows: Vec<std::collections::BTreeMap<String, serde_json::Value>>,
    /// Zero-based insert position; appends when omitted.
    #[serde(default)]
    pub position: Option<usize>,
}

/// `delete_rows`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct DeleteRowsParams {
    pub session_id: String,
    pub conditions: Vec<FilterCondition>,
    /// `and` or `or`; defaults to `and`.
    #[serde(default)]
    pub mode: Option<String>,
}

/// `update_rows`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpdateRowsParams {
    pub session_id: String,
    pub conditions: Vec<FilterCondition>,
    /// `and` or `or`; defaults to `and`.
    #[serde(default)]
    pub mode: Option<String>,
    /// Column → new value applied to every matching row.
    pub updates: std::collections::BTreeMap<String, serde_json::Value>,
}

/// `upsert_rows`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpsertRowsParams {
    pub session_id: String,
    /// Rows to upsert; each maps a column name to a value.
    pub rows: Vec<std::collections::BTreeMap<String, serde_json::Value>>,
    /// Key columns that decide whether a row replaces or appends.
    pub key_columns: Vec<String>,
}

/// `group_by_aggregate`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct GroupByParams {
    pub session_id: String,
    pub group_by: Vec<String>,
    /// Column → aggregate function mapping (`count`, `sum`, `mean`, `min`, `max`).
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
    /// Old name → new name mapping.
    pub mapping: std::collections::BTreeMap<String, String>,
}

/// `add_column`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct AddColumnParams {
    pub session_id: String,
    pub name: String,
    /// Constant value for every row.
    #[serde(default)]
    pub value: Option<serde_json::Value>,
    /// Formula following the closed grammar.
    #[serde(default)]
    pub formula: Option<String>,
}

/// `save_csv`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct SaveCsvParams {
    pub session_id: String,
    /// Write target. Leave empty to overwrite the session's source file.
    #[serde(default)]
    pub file_path: Option<String>,
}

/// `change_column_type`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ChangeColumnTypeParams {
    pub session_id: String,
    pub column: String,
    /// `int`, `float`, `str`, `bool`, `datetime`, `category`.
    pub dtype: String,
    /// `coerce` (default), `raise`, `ignore`.
    #[serde(default = "default_coerce")]
    pub errors: String,
}

fn default_coerce() -> String {
    "coerce".to_string()
}

/// `fill_missing_values`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct FillMissingParams {
    pub session_id: String,
    /// `drop`, `fill`, `forward`, `backward`, `mean`, `median`, `mode`.
    #[serde(default = "default_drop")]
    pub strategy: String,
    /// Fill value for the `fill` strategy.
    #[serde(default)]
    pub value: Option<serde_json::Value>,
    /// Columns to apply to. Leave empty for all.
    #[serde(default)]
    pub columns: Option<Vec<String>>,
}

fn default_drop() -> String {
    "drop".to_string()
}

/// `remove_duplicates`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct RemoveDuplicatesParams {
    pub session_id: String,
    /// Columns to consider. Leave empty for all.
    #[serde(default)]
    pub subset: Option<Vec<String>>,
    /// `first` (default), `last`, `none`.
    #[serde(default = "default_first")]
    pub keep: String,
}

fn default_first() -> String {
    "first".to_string()
}

/// `update_column`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpdateColumnParams {
    pub session_id: String,
    pub column: String,
    /// `replace`, `extract`, `split`, `strip`, `upper`, `lower`, `fill`.
    pub operation: String,
    /// Value for `fill`/`split`.
    #[serde(default)]
    pub value: Option<serde_json::Value>,
    /// Pattern for `replace`/`extract`/`split`.
    #[serde(default)]
    pub pattern: Option<String>,
    /// Replacement for `replace`.
    #[serde(default)]
    pub replacement: Option<String>,
}

/// `restore_to_operation`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct RestoreParams {
    pub session_id: String,
    /// Target revision ID.
    pub operation_id: String,
}

/// `export_history`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ExportHistoryParams {
    pub session_id: String,
    pub file_path: String,
    /// `json` (default) or `csv`.
    #[serde(default = "default_json")]
    pub format: String,
}

fn default_json() -> String {
    "json".to_string()
}

/// `export_csv`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ExportCsvParams {
    pub session_id: String,
    pub file_path: String,
    /// `csv` (default), `tsv`, `json`, `excel`, `html`, `markdown`, `parquet`.
    #[serde(default = "default_csv")]
    pub format: String,
    /// Text encoding. `utf-16`, `utf-16-le`, and `utf-16-be` apply to CSV/TSV;
    /// other formats accept `utf-8` only.
    #[serde(default = "default_utf8")]
    pub encoding: String,
}

fn default_csv() -> String {
    "csv".to_string()
}

fn default_utf8() -> String {
    "utf-8".to_string()
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CompareSessionsParams {
    pub left_session_id: String,
    pub right_session_id: String,
    /// Key columns; must exist in both sessions.
    pub keys: Vec<String>,
    /// Columns to compare. Defaults to columns with the same name on both sides.
    #[serde(default)]
    pub columns: Option<Vec<String>>,
    /// Examples per category. Defaults to 100, capped at 1000.
    #[serde(default)]
    pub max_examples: Option<usize>,
    /// Create a new session holding the diff table.
    #[serde(default)]
    pub create_diff_session: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LoadDataFileParams {
    /// Source file path.
    pub file_path: String,
    /// `csv`, `tsv`, `jsonl` or `parquet`. Inferred from the extension when omitted.
    #[serde(default)]
    pub format: Option<String>,
    /// Delimiter for csv/tsv. Defaults to `,` for csv and a tab for tsv.
    #[serde(default)]
    pub delimiter: Option<String>,
    /// Target session. Leave empty to create a new session.
    #[serde(default)]
    pub session_id: Option<String>,
    /// Text encoding for csv/tsv: `utf-8`, `utf-8-sig`, `utf-16`, `utf-16-le` or
    /// `utf-16-be`. Not accepted for jsonl/parquet.
    #[serde(default)]
    pub encoding: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct JoinSessionsParams {
    pub left_session_id: String,
    pub right_session_id: String,
    /// `inner` (default), `left`, `full`, `semi` or `anti`.
    #[serde(default)]
    pub how: Option<String>,
    pub left_on: Vec<String>,
    pub right_on: Vec<String>,
    /// Suffix for columns with the same name. Defaults to `_right`.
    #[serde(default)]
    pub suffix: Option<String>,
    /// Row ceiling for the result. Defaults to 1,000,000, capped at 10,000,000.
    #[serde(default)]
    pub max_rows: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PivotTableParams {
    pub session_id: String,
    /// Index columns.
    pub index: Vec<String>,
    /// Columns whose values become new columns.
    pub columns: Vec<String>,
    /// Value column to aggregate.
    pub values: String,
    /// `sum`, `mean`, `min`, `max`, `count`, `first` or `last`.
    pub aggregation: String,
    /// Column ceiling for the result. Defaults to 1,000, capped at 10,000.
    #[serde(default)]
    pub max_columns: Option<usize>,
}
