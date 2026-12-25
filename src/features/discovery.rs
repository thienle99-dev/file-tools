//! Tool discovery: registry, grouping, meta-tools and the discovery dispatch.

use rmcp::handler::server::tool::ToolCallContext;
use rmcp::model::{CallToolRequestParams, CallToolResponse, CallToolResult, Tool};
use rmcp::service::RequestContext;
use rmcp::RoleServer;
use schemars::JsonSchema;

use crate::features::server_state::FileToolsServer;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolMode {
    Discovery,
    Full,
}

#[derive(Debug, Clone, serde::Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SearchParams {
    query: String,
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
    /// Number of matches to skip, for paging through results. Defaults to 0.
    #[serde(default)]
    offset: Option<usize>,
    #[serde(default)]
    include_schema: bool,
}
#[derive(Debug, Clone, serde::Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SchemaParams {
    name: String,
}
#[derive(Debug, Clone, serde::Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExecuteParams {
    name: String,
    arguments: serde_json::Value,
}

/// No parameters.
#[derive(Debug, Clone, Default, serde::Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct EmptyDiscoveryParams {}

/// `get_tool_examples`.
#[derive(Debug, Clone, serde::Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ExamplesParams {
    name: String,
}

/// Per-tool call counters and latency totals.
#[derive(Debug, Clone, Default)]
pub(crate) struct ToolMetrics {
    pub(crate) calls: u64,
    pub(crate) errors: u64,
    pub(crate) total_ns: u128,
}

pub(crate) struct ToolRegistry {
    pub(crate) router: rmcp::handler::server::router::tool::ToolRouter<FileToolsServer>,
    tools: Vec<(Tool, String, Vec<String>)>,
    /// Call counters, keyed by tool name.
    pub(crate) metrics: std::sync::Mutex<std::collections::HashMap<String, ToolMetrics>>,
    /// When the registry was created, for the uptime figure.
    pub(crate) started: std::time::Instant,
}
impl ToolRegistry {
    pub(crate) fn new(
        router: rmcp::handler::server::router::tool::ToolRouter<FileToolsServer>,
    ) -> Self {
        let tools = router
            .list_all()
            .into_iter()
            .map(|t| {
                let group = tool_group(&t.name).to_string();
                let words = format!(
                    "{} {}",
                    t.name.replace('_', " "),
                    t.description.as_deref().unwrap_or("")
                )
                .to_lowercase()
                .split(|c: char| !c.is_alphanumeric())
                .filter(|s| s.len() > 1)
                .map(str::to_owned)
                .collect();
                (t, group, words)
            })
            .collect();
        Self {
            router,
            tools,
            metrics: std::sync::Mutex::new(std::collections::HashMap::new()),
            started: std::time::Instant::now(),
        }
    }

    /// Records one finished call: its latency and whether it failed.
    pub(crate) fn record(&self, name: &str, elapsed: std::time::Duration, failed: bool) {
        let mut metrics = self.metrics.lock().unwrap_or_else(|e| e.into_inner());
        let entry = metrics.entry(name.to_string()).or_default();
        entry.calls += 1;
        entry.total_ns = entry.total_ns.saturating_add(elapsed.as_nanos());
        if failed {
            entry.errors += 1;
        }
    }
}
pub(crate) fn tool_group(name: &str) -> &'static str {
    if name == "health_check"
        || name == "get_server_info"
        || name == "get_server_metrics"
        || name == "get_memory_usage"
    {
        "server"
    } else if matches!(
        name,
        "add_report_filter"
            | "remove_report_filter"
            | "clear_filters"
            | "set_page_filters"
            | "set_visual_filters"
            | "get_visual_interactions"
            | "set_visual_interactions"
            | "get_slicer_sync"
            | "set_slicer_sync"
            | "set_drillthrough_fields"
            | "find_field_references"
            | "replace_field_references"
            | "replace_measure_references"
            | "find_broken_references"
            | "find_orphan_resources"
            | "get_page_dependencies"
            | "apply_design_system"
            | "generate_mobile_layout"
            | "generate_dashboard"
    ) {
        "report_layout"
    } else if name.contains("excel")
        || name.contains("sheet")
        || name.contains("cell")
        || name.contains("range")
        || name.contains("formula")
        || name.contains("workbook")
    {
        "excel"
    } else if name.contains("pbix") {
        "pbix"
    } else if name.starts_with("powerbi_model_")
        || name.starts_with("powerbi_relationship_")
        || name.starts_with("powerbi_measure_")
        || name.starts_with("powerbi_dax_")
    {
        "powerbi_model"
    } else if name.starts_with("powerbi_report_") || name.starts_with("powerbi_theme_") {
        "powerbi_report"
    } else if name.contains("visual") || name.contains("report") || name.contains("bookmark") {
        "report_layout"
    } else if name.contains("yaml") || name.contains("toml") {
        "yaml_toml"
    } else if name.ends_with("json")
        || name.ends_with("xml")
        || name.contains("_json")
        || name.contains("_xml")
    {
        "json_xml"
    } else if name.contains("markdown") {
        "markdown"
    } else if name.contains("pdf") {
        "pdf"
    } else if name.contains("archive") || name == "pack_archive" {
        "archive"
    } else if name == "load_data_file" {
        "csv"
    } else if name.contains("file") || name.contains("directory") || name.contains("files") {
        "filesystem"
    } else {
        "csv"
    }
}

/// Discovery groups with a short description, in display order.
pub(crate) const GROUPS: [(&str, &str); 13] = [
    ("csv", "CSV sessions, transforms, analytics and persistence"),
    ("excel", "XLSX workbooks, sheets, cells and formulas"),
    ("pbix", "PBIX package inspection"),
    ("powerbi_model", "Power BI semantic model and DAX"),
    ("powerbi_report", "Power BI report visuals and themes"),
    ("report_layout", "Report layout and bookmarks"),
    ("json_xml", "JSON and XML structured files"),
    ("yaml_toml", "YAML and TOML structured files"),
    ("markdown", "Markdown documents"),
    ("filesystem", "File and directory operations"),
    ("pdf", "PDF information and text extraction"),
    ("archive", "Archive packing and unpacking"),
    ("server", "Server status, resources and metrics"),
];

/// How a tool affects state, derived from its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Classification {
    /// Reads data only.
    Read,
    /// Changes an in-memory session.
    Mutation,
    /// Writes to a file or the filesystem.
    Write,
    /// Removes or destroys data.
    Destructive,
}

impl Classification {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Classification::Read => "read",
            Classification::Mutation => "mutation",
            Classification::Write => "write",
            Classification::Destructive => "destructive",
        }
    }
}

/// Classifies a tool by its name prefix. Checked most destructive first.
pub(crate) fn classify(name: &str) -> Classification {
    const DESTRUCTIVE: [&str; 7] = [
        "delete_",
        "remove_",
        "clear_",
        "drop_",
        "close_",
        "unprotect_",
        "reset_",
    ];
    const WRITE: [&str; 3] = ["save_", "export_", "upload_"];
    const READ: [&str; 13] = [
        "get_",
        "list_",
        "read_",
        "search_",
        "find_",
        "validate_",
        "check_",
        "compare_",
        "preview_",
        "inspect_",
        "query_",
        "profile_",
        "detect_",
    ];
    if DESTRUCTIVE.iter().any(|prefix| name.starts_with(prefix)) {
        Classification::Destructive
    } else if WRITE.iter().any(|prefix| name.starts_with(prefix)) {
        Classification::Write
    } else if READ.iter().any(|prefix| name.starts_with(prefix)) {
        Classification::Read
    } else {
        Classification::Mutation
    }
}

/// Maps a Vietnamese or English group alias to a discovery group.
///
/// Only aliases that are not already tool names are listed, so a search for a
/// real tool name keeps its exact-match behaviour.
pub(crate) fn group_alias(query: &str) -> Option<&'static str> {
    match query {
        "bảng tính" => Some("excel"),
        "dữ liệu" => Some("csv"),
        "tệp" | "thư mục" => Some("filesystem"),
        "báo cáo" => Some("report_layout"),
        "biểu đồ" => Some("powerbi_report"),
        "văn bản" => Some("markdown"),
        "nén" => Some("archive"),
        _ => None,
    }
}

/// Example arguments for a tool.
///
/// Curated examples cover the most used tools; every other tool gets one example
/// built from its required schema fields.
fn tool_examples(name: &str, schema: &serde_json::Value) -> Vec<serde_json::Value> {
    let curated: Option<(&str, serde_json::Value)> = match name {
        "load_csv" => Some((
            "Load a CSV file into a new session",
            serde_json::json!({"file_path": "/data/report.csv"}),
        )),
        "filter_rows" => Some((
            "Keep rows where salary is above 150",
            serde_json::json!({
                "session_id": "<session_id>",
                "conditions": [{"column": "salary", "operator": ">", "value": 150}]
            }),
        )),
        "sort_rows" => Some((
            "Sort by one column descending",
            serde_json::json!({
                "session_id": "<session_id>",
                "columns": [{"column": "salary", "descending": true}]
            }),
        )),
        "group_by_aggregate" => Some((
            "Sum salary per department",
            serde_json::json!({
                "session_id": "<session_id>",
                "group_by": ["dept"],
                "aggregations": {"salary": "sum"}
            }),
        )),
        "join_sessions" => Some((
            "Inner join two sessions on a key column",
            serde_json::json!({
                "left_session_id": "<session_id>",
                "right_session_id": "<session_id>",
                "left_on": ["id"],
                "right_on": ["id"],
                "how": "inner"
            }),
        )),
        "pivot_table" => Some((
            "Pivot long data to wide, summing values",
            serde_json::json!({
                "session_id": "<session_id>",
                "index": ["region"],
                "columns": ["kind"],
                "values": "amount",
                "aggregation": "sum"
            }),
        )),
        "get_statistics" => Some((
            "Summarise every numeric column",
            serde_json::json!({"session_id": "<session_id>"}),
        )),
        "export_csv" => Some((
            "Export the session to UTF-16 LE CSV",
            serde_json::json!({
                "session_id": "<session_id>",
                "file_path": "/data/out.csv",
                "format": "csv",
                "encoding": "utf-16-le"
            }),
        )),
        "read_json" => Some((
            "Read one subtree with a JSON Pointer",
            serde_json::json!({"file_path": "/data/app.json", "pointer": "/server/ports"}),
        )),
        "patch_yaml" => Some((
            "Preview setting a nested YAML value",
            serde_json::json!({
                "file_path": "/data/app.yaml",
                "operations": [{"op": "set", "path": "server.host", "value": "example.com"}],
                "dry_run": true
            }),
        )),
        "search_tools" => Some((
            "Page through CSV tools",
            serde_json::json!({"query": "csv", "group": "csv", "limit": 10, "offset": 0}),
        )),
        "get_memory_usage" => Some((
            "Report process memory and session estimates",
            serde_json::json!({}),
        )),
        _ => None,
    };

    if let Some((description, arguments)) = curated {
        return vec![serde_json::json!({"description": description, "arguments": arguments})];
    }

    // Fallback: fill every required field with a placeholder of its JSON type.
    let mut arguments = serde_json::Map::new();
    let required = schema
        .get("required")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let properties = schema
        .get("properties")
        .and_then(serde_json::Value::as_object);
    for field in required {
        let Some(field) = field.as_str() else {
            continue;
        };
        let kind = properties
            .and_then(|props| props.get(field))
            .and_then(|prop| prop.get("type"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("string");
        let placeholder = match kind {
            "integer" | "number" => serde_json::json!(0),
            "boolean" => serde_json::json!(false),
            "array" => serde_json::json!([]),
            "object" => serde_json::json!({}),
            _ => serde_json::json!(format!("<{field}>")),
        };
        arguments.insert(field.to_string(), placeholder);
    }
    vec![serde_json::json!({
        "description": "Minimal arguments built from the required schema fields",
        "arguments": serde_json::Value::Object(arguments),
    })]
}

fn meta_tools() -> Vec<Tool> {
    vec![
        Tool::new(
            "search_tools",
            "Search registered tools by name, keywords, aliases, and description.",
            rmcp::handler::server::common::schema_for_input::<SearchParams>().unwrap(),
        ),
        Tool::new(
            "get_tool_schema",
            "Get the exact input schema and usage metadata for a registered tool.",
            rmcp::handler::server::common::schema_for_input::<SchemaParams>().unwrap(),
        ),
        Tool::new(
            "execute_tool",
            "Execute one registered tool using its original handler.",
            rmcp::handler::server::common::schema_for_input::<ExecuteParams>().unwrap(),
        ),
        Tool::new(
            "list_tool_groups",
            "List the discovery groups with their tool counts and descriptions.",
            rmcp::handler::server::common::schema_for_input::<EmptyDiscoveryParams>().unwrap(),
        ),
        Tool::new(
            "get_tool_examples",
            "Get example arguments for a registered tool.",
            rmcp::handler::server::common::schema_for_input::<ExamplesParams>().unwrap(),
        ),
    ]
}

impl FileToolsServer {
    /// Tools exposed for the current mode.
    pub(crate) fn list_tools_for_mode(&self) -> Vec<Tool> {
        if self.mode == ToolMode::Full {
            self.registry
                .tools
                .iter()
                .map(|(t, _, _)| t.clone())
                .collect()
        } else {
            meta_tools()
        }
    }

    /// Look up one exposed tool by name.
    pub(crate) fn find_tool(&self, name: &str) -> Option<Tool> {
        if self.mode == ToolMode::Full {
            self.registry
                .tools
                .iter()
                .find(|(t, _, _)| t.name == name)
                .map(|(t, _, _)| t.clone())
        } else {
            meta_tools().into_iter().find(|t| t.name == name)
        }
    }

    /// Dispatch one discovery-mode meta-tool call.
    pub(crate) async fn call_discovery_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, rmcp::ErrorData> {
        let name = request.name.to_string();
        let args = request.arguments.unwrap_or_default();
        match name.as_str() {
            "search_tools" => {
                let p: SearchParams = serde_json::from_value(serde_json::Value::Object(args))
                    .map_err(|e| rmcp::ErrorData::invalid_params(e.to_string(), None))?;
                let query = p.query.trim().to_lowercase();
                if query.is_empty() {
                    return Err(rmcp::ErrorData::invalid_params(
                        "query must not be empty",
                        None,
                    ));
                }
                if p.limit == Some(0) {
                    return Err(rmcp::ErrorData::invalid_params(
                        "limit must be greater than zero",
                        None,
                    ));
                }
                let limit = p.limit.unwrap_or(5).min(10);
                let offset = p.offset.unwrap_or(0);
                if p.group
                    .as_deref()
                    .is_some_and(|g| !GROUPS.iter().any(|(name, _)| *name == g))
                {
                    return Err(rmcp::ErrorData::invalid_params("unknown group", None));
                }
                let group = p.group.as_deref();
                // A Vietnamese or English group word narrows the search to that
                // group, unless the caller already chose one explicitly.
                let aliased_group = group_alias(&query);
                let terms = query.split_whitespace().collect::<Vec<_>>();
                let mut idf_by_term = std::collections::HashMap::<&str, f64>::new();
                for term in &terms {
                    idf_by_term.entry(term).or_insert_with(|| {
                        ((self.registry.tools.len() as f64 + 1.0)
                            / (1.0
                                + self
                                    .registry
                                    .tools
                                    .iter()
                                    .filter(|(_, _, words)| words.iter().any(|word| word == term))
                                    .count() as f64))
                            .ln()
                    });
                }
                let mut rows = self
                    .registry
                    .tools
                    .iter()
                    .filter(|(_, g, _)| group.is_none_or(|wanted| wanted == g))
                    .filter_map(|(tool, g, words)| {
                        let name_l = tool.name.to_lowercase();
                        let desc = tool.description.as_deref().unwrap_or("");
                        let exact = name_l == query;
                        let alias = name_l.replace('_', " ") == query
                            || (query == "spreadsheet" && *g == "excel")
                            || (query == "power bi" && (*g == "pbix" || *g == "report_layout"))
                            || (query == "workbook" && *g == "excel")
                            || (query == "dataframe" && *g == "csv")
                            || (group.is_none() && aliased_group == Some(g.as_str()));
                        let term_hits = terms
                            .iter()
                            .filter(|q| words.iter().any(|w| w == *q || w.contains(*q)))
                            .count();
                        let bm25 = terms
                            .iter()
                            .map(|q| {
                                let tf = words.iter().filter(|w| w.as_str() == *q).count() as f64;
                                let idf = idf_by_term.get(*q).copied().unwrap_or_default();
                                if tf > 0.0 {
                                    idf * (tf * 2.2 / (tf + 1.2))
                                } else {
                                    0.0
                                }
                            })
                            .sum::<f64>();
                        let score = if exact {
                            1e6
                        } else if alias {
                            1e5
                        } else {
                            term_hits as f64 * 100.0 + bm25
                        };
                        (score > 0.0).then(|| {
                            let mut row = serde_json::json!({
                                "name": tool.name,
                                "description": desc,
                                "group": g,
                                "classification": classify(&tool.name).as_str(),
                            });
                            if p.include_schema {
                                row["input_schema"] =
                                    serde_json::Value::Object((*tool.input_schema).clone());
                            }
                            (score, tool.name.clone(), row)
                        })
                    })
                    .collect::<Vec<_>>();
                rows.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
                let total_matches = rows.len();
                let results = rows
                    .into_iter()
                    .skip(offset)
                    .take(limit)
                    .map(|(_, _, v)| v)
                    .collect::<Vec<_>>();
                let has_more = offset + results.len() < total_matches;
                Ok(CallToolResult::structured(serde_json::json!({
                    "results": results,
                    "total_matches": total_matches,
                    "has_more": has_more,
                    "offset": offset,
                    "limit": limit,
                }))
                .into())
            }
            "list_tool_groups" => {
                let mut groups = Vec::new();
                for (name, description) in GROUPS {
                    let count = self
                        .registry
                        .tools
                        .iter()
                        .filter(|(_, g, _)| g == name)
                        .count();
                    groups.push(serde_json::json!({
                        "name": name,
                        "count": count,
                        "description": description,
                    }));
                }
                Ok(CallToolResult::structured(serde_json::json!({
                    "success": true,
                    "groups": groups,
                    "total_tools": self.registry.tools.len(),
                }))
                .into())
            }
            "get_tool_examples" => {
                let p: ExamplesParams = serde_json::from_value(serde_json::Value::Object(args))
                    .map_err(|e| rmcp::ErrorData::invalid_params(e.to_string(), None))?;
                let (tool, group, _) = self
                    .registry
                    .tools
                    .iter()
                    .find(|(t, _, _)| t.name == p.name)
                    .ok_or_else(|| rmcp::ErrorData::invalid_params("unknown tool", None))?;
                let schema = serde_json::Value::Object((*tool.input_schema).clone());
                let examples = tool_examples(&p.name, &schema);
                Ok(CallToolResult::structured(serde_json::json!({
                    "success": true,
                    "name": tool.name,
                    "group": group,
                    "examples": examples,
                }))
                .into())
            }
            "get_tool_schema" => {
                let p: SchemaParams = serde_json::from_value(serde_json::Value::Object(args))
                    .map_err(|e| rmcp::ErrorData::invalid_params(e.to_string(), None))?;
                let (tool, group, _) = self
                    .registry
                    .tools
                    .iter()
                    .find(|(t, _, _)| t.name == p.name)
                    .ok_or_else(|| rmcp::ErrorData::invalid_params("unknown tool", None))?;
                let schema = serde_json::Value::Object((*tool.input_schema).clone());
                let required = schema
                    .get("required")
                    .cloned()
                    .unwrap_or_else(|| serde_json::json!([]));
                let mut defaults = serde_json::Map::new();
                if let Some(props) = schema
                    .get("properties")
                    .and_then(serde_json::Value::as_object)
                {
                    for (key, value) in props {
                        if let Some(d) = value.get("default") {
                            defaults.insert(key.clone(), d.clone());
                        }
                    }
                }
                let mut constraints = serde_json::Map::new();
                if let Some(props) = schema
                    .get("properties")
                    .and_then(serde_json::Value::as_object)
                {
                    for (key, value) in props {
                        let mut detail = serde_json::Map::new();
                        for field in [
                            "description",
                            "enum",
                            "minimum",
                            "maximum",
                            "minLength",
                            "maxLength",
                            "minItems",
                            "maxItems",
                            "pattern",
                        ] {
                            if let Some(v) = value.get(field) {
                                detail.insert(field.to_string(), v.clone());
                            }
                        }
                        if !detail.is_empty() {
                            constraints.insert(key.clone(), serde_json::Value::Object(detail));
                        }
                    }
                }
                Ok(CallToolResult::structured(serde_json::json!({"name":tool.name,"description":tool.description,"group":group,"input_schema":schema,"required":required,"defaults":defaults,"usage_constraints":constraints,"annotations":tool.annotations})).into())
            }
            "execute_tool" => {
                let p: ExecuteParams = serde_json::from_value(serde_json::Value::Object(args))
                    .map_err(|e| rmcp::ErrorData::invalid_params(e.to_string(), None))?;
                if matches!(
                    p.name.as_str(),
                    "search_tools" | "get_tool_schema" | "execute_tool"
                ) {
                    return Err(rmcp::ErrorData::invalid_params(
                        "meta-tools cannot be dispatched",
                        None,
                    ));
                }
                if !self.registry.tools.iter().any(|(t, _, _)| t.name == p.name) {
                    return Err(rmcp::ErrorData::invalid_params("unknown tool", None));
                }
                let arguments = p.arguments.as_object().cloned().ok_or_else(|| {
                    rmcp::ErrorData::invalid_params("arguments must be an object", None)
                })?;
                let ct = context.ct.clone();
                crate::features::csv::service::REQUEST_CANCELLATION
                    .scope(
                        ct,
                        self.registry.router.call(ToolCallContext::new(
                            self,
                            CallToolRequestParams::new(p.name).with_arguments(arguments),
                            context,
                        )),
                    )
                    .await
            }
            _ => Err(rmcp::ErrorData::invalid_params("tool not found", None)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_tools_by_name_prefix() {
        assert_eq!(classify("get_statistics"), Classification::Read);
        assert_eq!(classify("search_tools"), Classification::Read);
        assert_eq!(classify("preview_excel_changes"), Classification::Read);
        assert_eq!(classify("write_cell"), Classification::Mutation);
        assert_eq!(classify("set_formula"), Classification::Mutation);
        assert_eq!(classify("save_csv"), Classification::Write);
        assert_eq!(classify("export_excel"), Classification::Write);
        assert_eq!(classify("delete_excel_rows"), Classification::Destructive);
        assert_eq!(classify("clear_range"), Classification::Destructive);
        assert_eq!(classify("unprotect_sheet"), Classification::Destructive);
    }

    #[test]
    fn destructive_wins_over_other_prefixes() {
        // `remove_report_filter` starts with remove_ and must not read as a read.
        assert_eq!(
            classify("remove_report_filter"),
            Classification::Destructive
        );
    }

    #[test]
    fn group_aliases_map_vietnamese_and_english_words() {
        assert_eq!(group_alias("bảng tính"), Some("excel"));
        assert_eq!(group_alias("dữ liệu"), Some("csv"));
        assert_eq!(group_alias("tệp"), Some("filesystem"));
        assert_eq!(group_alias("thư mục"), Some("filesystem"));
        assert_eq!(group_alias("báo cáo"), Some("report_layout"));
        assert_eq!(group_alias("biểu đồ"), Some("powerbi_report"));
        assert_eq!(group_alias("văn bản"), Some("markdown"));
        assert_eq!(group_alias("nén"), Some("archive"));
        // A real tool name is not a group alias, so exact matches keep working.
        assert_eq!(group_alias("load_csv"), None);
    }

    #[test]
    fn every_group_alias_targets_a_known_group() {
        for query in [
            "bảng tính",
            "dữ liệu",
            "tệp",
            "thư mục",
            "báo cáo",
            "biểu đồ",
            "văn bản",
            "nén",
        ] {
            let group = group_alias(query).expect("alias");
            assert!(
                GROUPS.iter().any(|(name, _)| *name == group),
                "{query} -> {group} must be a known group"
            );
        }
    }

    #[test]
    fn examples_fall_back_to_required_schema_fields() {
        let schema = serde_json::json!({
            "type": "object",
            "required": ["session_id", "count"],
            "properties": {
                "session_id": {"type": "string"},
                "count": {"type": "integer"}
            }
        });
        let examples = tool_examples("some_uncurated_tool", &schema);
        assert_eq!(examples.len(), 1);
        let arguments = &examples[0]["arguments"];
        assert_eq!(arguments["session_id"], "<session_id>");
        assert_eq!(arguments["count"], 0);
    }

    #[test]
    fn curated_examples_are_returned_for_known_tools() {
        let examples = tool_examples("load_csv", &serde_json::json!({}));
        assert_eq!(examples.len(), 1);
        assert_eq!(examples[0]["arguments"]["file_path"], "/data/report.csv");
    }
}
