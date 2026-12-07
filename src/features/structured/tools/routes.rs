//! structured_file tool group: JSON and XML.

use super::*;

fn structured_error(error: String) -> Json<serde_json::Value> {
    let code = error
        .split(':')
        .next()
        .unwrap_or("structured_error")
        .to_string();
    Json(serde_json::json!({
        "success": false,
        "error": error,
        "code": code,
    }))
}

#[tool_router(router = tool_router_structured, vis = "pub(crate)")]
impl CsvServer {
    #[tool(
        description = "Read a JSON file, optionally a subtree selected by an RFC 6901 JSON Pointer."
    )]
    fn read_json(&self, Parameters(p): Parameters<ReadJsonParams>) -> Json<serde_json::Value> {
        match crate::features::structured::json::read_json(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
            p.pointer.as_deref(),
        ) {
            Ok(result) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "value": result.value,
                "type": result.value_type,
                "pointer": result.pointer,
                "size_bytes": result.size_bytes,
                "had_bom": result.had_bom,
            })),
            Err(error) => structured_error(error),
        }
    }

    #[tool(
        description = "Query a JSON file with a JSON Pointer or a JSONPath subset ($, .key, ['key'], [n], [*], ..key, ..*)."
    )]
    fn query_json(&self, Parameters(p): Parameters<QueryJsonParams>) -> Json<serde_json::Value> {
        match crate::features::structured::json::query_json(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
            &p.query,
            p.query_type.as_deref(),
            p.max_results,
        ) {
            Ok(result) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "query": p.query,
                "query_type": result.query_type,
                "matches": result.matches,
                "count": result.count,
                "truncated": result.truncated,
            })),
            Err(error) => structured_error(error),
        }
    }

    #[tool(
        description = "Apply RFC 6902 JSON Patch operations to a file; dry_run defaults to true and a failed operation writes nothing."
    )]
    fn patch_json(&self, Parameters(p): Parameters<PatchJsonParams>) -> Json<serde_json::Value> {
        match crate::features::structured::json::patch_json(
            &self.coordinator,
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
            &p.operations,
            p.dry_run.unwrap_or(true),
        ) {
            Ok(result) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "applied": result.applied,
                "changed": result.changed,
                "operations": result.operations,
                "before_bytes": result.before_bytes,
                "after_bytes": result.after_bytes,
                "result": result.result,
            })),
            Err(error) => structured_error(error),
        }
    }

    #[tool(
        description = "Validate JSON syntax and report the error line, column and top-level type without modifying the file."
    )]
    fn validate_json(
        &self,
        Parameters(p): Parameters<ValidateJsonParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::structured::json::validate_json(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
        ) {
            Ok(result) => {
                let mut body = serde_json::json!({
                    "success": true,
                    "file_path": p.file_path,
                    "valid": result.valid,
                    "top_level_type": result.top_level_type,
                    "size_bytes": result.size_bytes,
                    "had_bom": result.had_bom,
                });
                if let Some(error) = result.error {
                    body["error"] = serde_json::Value::String(error);
                }
                if let Some(line) = result.line {
                    body["line"] = serde_json::Value::from(line);
                }
                if let Some(column) = result.column {
                    body["column"] = serde_json::Value::from(column);
                }
                Json(body)
            }
            Err(error) => structured_error(error),
        }
    }

    #[tool(
        description = "Pretty-print or compact a JSON file; indent 0 compacts and dry_run defaults to true."
    )]
    fn format_json(&self, Parameters(p): Parameters<FormatJsonParams>) -> Json<serde_json::Value> {
        match crate::features::structured::json::format_json(
            &self.coordinator,
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
            p.indent,
            p.sort_keys.unwrap_or(false),
            p.dry_run.unwrap_or(true),
        ) {
            Ok(result) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "applied": result.applied,
                "changed": result.changed,
                "before_bytes": result.before_bytes,
                "after_bytes": result.after_bytes,
                "content": result.content,
                "truncated": result.truncated,
            })),
            Err(error) => structured_error(error),
        }
    }

    #[tool(
        description = "Compare two JSON files structurally and list added, removed or changed values by JSON Pointer."
    )]
    fn diff_json(&self, Parameters(p): Parameters<DiffJsonParams>) -> Json<serde_json::Value> {
        match crate::features::structured::json::diff_json(
            std::path::Path::new(&p.left_path),
            std::path::Path::new(&p.right_path),
            self.info.max_file_size_bytes,
            p.max_differences,
        ) {
            Ok(result) => Json(serde_json::json!({
                "success": true,
                "left_path": p.left_path,
                "right_path": p.right_path,
                "identical": result.identical,
                "differences": result.differences,
                "truncated": result.truncated,
                "left_size_bytes": result.left_size_bytes,
                "right_size_bytes": result.right_size_bytes,
            })),
            Err(error) => structured_error(error),
        }
    }

    #[tool(
        description = "Read an XML file as a nested tree, optionally narrowed by an element selector such as /root/item[2] or //item."
    )]
    fn read_xml(&self, Parameters(p): Parameters<ReadXmlParams>) -> Json<serde_json::Value> {
        match crate::features::structured::xml::read_xml(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
            p.path.as_deref(),
            p.max_depth,
        ) {
            Ok(result) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "path": p.path,
                "nodes": result.nodes,
                "count": result.count,
                "element_count": result.element_count,
            })),
            Err(error) => structured_error(error),
        }
    }

    #[tool(
        description = "Edit XML by selector using set_text, set_attribute, remove_attribute, remove_element, insert_child or replace_element; dry_run defaults to true."
    )]
    fn patch_xml(&self, Parameters(p): Parameters<PatchXmlParams>) -> Json<serde_json::Value> {
        match crate::features::structured::xml::patch_xml(
            &self.coordinator,
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
            &p.operations,
            p.dry_run.unwrap_or(true),
        ) {
            Ok(result) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "applied": result.applied,
                "changed": result.changed,
                "operations": result.operations,
                "before_bytes": result.before_bytes,
                "after_bytes": result.after_bytes,
                "xml": result.xml,
                "truncated": result.truncated,
            })),
            Err(error) => structured_error(error),
        }
    }
}
