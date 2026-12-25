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

pub(crate) struct ToolRegistry {
    pub(crate) router: rmcp::handler::server::router::tool::ToolRouter<FileToolsServer>,
    tools: Vec<(Tool, String, Vec<String>)>,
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
        Self { router, tools }
    }
}
pub(crate) fn tool_group(name: &str) -> &'static str {
    if name == "health_check" || name == "get_server_info" {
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
                let groups = [
                    "csv",
                    "excel",
                    "pbix",
                    "powerbi_model",
                    "powerbi_report",
                    "report_layout",
                    "json_xml",
                    "yaml_toml",
                    "markdown",
                    "filesystem",
                    "pdf",
                    "archive",
                    "server",
                ];
                if p.group.as_deref().is_some_and(|g| !groups.contains(&g)) {
                    return Err(rmcp::ErrorData::invalid_params("unknown group", None));
                }
                let group = p.group.as_deref();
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
                            || (query == "dataframe" && *g == "csv");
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
                            let mut row =
                                serde_json::json!({"name":tool.name,"description":desc,"group":g});
                            if p.include_schema {
                                row["input_schema"] =
                                    serde_json::Value::Object((*tool.input_schema).clone());
                            }
                            (score, tool.name.clone(), row)
                        })
                    })
                    .collect::<Vec<_>>();
                rows.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
                let results = rows
                    .into_iter()
                    .take(limit)
                    .map(|(_, _, v)| v)
                    .collect::<Vec<_>>();
                Ok(CallToolResult::structured(serde_json::json!({"results":results})).into())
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
