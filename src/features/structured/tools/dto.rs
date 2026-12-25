//! Parameter schemas for structured JSON/XML tools.

use schemars::JsonSchema;
use serde::Deserialize;

pub use crate::features::structured::json::JsonPatchOperation;
pub use crate::features::structured::toml::TomlPatchOperation;
pub use crate::features::structured::xml::XmlPatchOperation;
pub use crate::features::structured::yaml::YamlPatchOperation;

/// `read_json`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReadJsonParams {
    /// JSON file path.
    pub file_path: String,
    /// Optional JSON Pointer (RFC 6901) selecting a subtree, e.g. `/Report/Layout`.
    #[serde(default)]
    pub pointer: Option<String>,
}

/// `query_json`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct QueryJsonParams {
    /// JSON file path.
    pub file_path: String,
    /// JSON Pointer or JSONPath expression.
    pub query: String,
    /// `pointer`, `jsonpath`, or omitted to detect from the query.
    #[serde(default)]
    pub query_type: Option<String>,
    /// Maximum matches returned. Defaults to 200, capped at 1000.
    #[serde(default)]
    pub max_results: Option<usize>,
}

/// `patch_json`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct PatchJsonParams {
    /// JSON file path.
    pub file_path: String,
    /// RFC 6902 operations, applied in order.
    pub operations: Vec<JsonPatchOperation>,
    /// Preview only. Defaults to true.
    #[serde(default)]
    pub dry_run: Option<bool>,
}

/// `validate_json`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ValidateJsonParams {
    /// JSON file path.
    pub file_path: String,
}

/// `format_json`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct FormatJsonParams {
    /// JSON file path.
    pub file_path: String,
    /// Spaces per level; 0 writes compact JSON. Defaults to 2, capped at 8.
    #[serde(default)]
    pub indent: Option<u8>,
    /// Sort object keys recursively. Defaults to false.
    #[serde(default)]
    pub sort_keys: Option<bool>,
    /// Preview only. Defaults to true.
    #[serde(default)]
    pub dry_run: Option<bool>,
}

/// `diff_json`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct DiffJsonParams {
    /// Left JSON file.
    pub left_path: String,
    /// Right JSON file.
    pub right_path: String,
    /// Maximum differences returned. Defaults to 200, capped at 5000.
    #[serde(default)]
    pub max_differences: Option<usize>,
}

/// `read_xml`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReadXmlParams {
    /// XML file path.
    pub file_path: String,
    /// Optional element selector: `/root/item[2]`, `root/item`, `//item` or `*`.
    #[serde(default)]
    pub path: Option<String>,
    /// Maximum child depth included in the tree. Defaults to 32, capped at 128.
    #[serde(default)]
    pub max_depth: Option<usize>,
}

/// `patch_xml`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct PatchXmlParams {
    /// XML file path.
    pub file_path: String,
    /// Operations applied in order; each sees the previous result.
    pub operations: Vec<XmlPatchOperation>,
    /// Preview only. Defaults to true.
    #[serde(default)]
    pub dry_run: Option<bool>,
}

/// `read_yaml`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReadYamlParams {
    /// YAML file path.
    pub file_path: String,
    /// Optional dot + index path selecting one subtree, e.g. `server.ports[0].name`.
    #[serde(default)]
    pub path: Option<String>,
}

/// `patch_yaml`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct PatchYamlParams {
    /// YAML file path.
    pub file_path: String,
    /// Operations applied in order; each sees the previous result.
    pub operations: Vec<YamlPatchOperation>,
    /// Preview only. Defaults to true.
    #[serde(default)]
    pub dry_run: Option<bool>,
}

/// `read_toml`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReadTomlParams {
    /// TOML file path.
    pub file_path: String,
    /// Optional dot + index path selecting one subtree, e.g. `server.ports[0].name`.
    #[serde(default)]
    pub path: Option<String>,
}

/// `patch_toml`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct PatchTomlParams {
    /// TOML file path.
    pub file_path: String,
    /// Operations applied in order; each sees the previous result.
    pub operations: Vec<TomlPatchOperation>,
    /// Preview only. Defaults to true.
    #[serde(default)]
    pub dry_run: Option<bool>,
}
