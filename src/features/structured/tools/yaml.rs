//! structured_file YAML tool group.

use super::*;

#[tool_router(router = tool_router_structured_yaml, vis = "pub(crate)")]
impl FileToolsServer {
    #[tool(
        description = "Read a YAML file, optionally narrowing to one dot + index path such as server.ports[0].name."
    )]
    fn read_yaml(&self, Parameters(p): Parameters<ReadYamlParams>) -> Json<serde_json::Value> {
        match crate::features::structured::yaml::read_yaml(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
            p.path.as_deref(),
        ) {
            Ok(result) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "path": result.path,
                "type": result.value_type,
                "value": result.value,
                "size_bytes": result.size_bytes,
                "had_bom": result.had_bom,
                "warnings": result.warnings,
            })),
            Err(error) => structured_error(error),
        }
    }

    #[tool(
        description = "Edit YAML by dot + index path using set, remove or insert; comments and formatting outside the edited value are kept and dry_run defaults to true."
    )]
    fn patch_yaml(&self, Parameters(p): Parameters<PatchYamlParams>) -> Json<serde_json::Value> {
        match crate::features::structured::yaml::patch_yaml(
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
                "content": result.content,
                "truncated": result.truncated,
            })),
            Err(error) => structured_error(error),
        }
    }
}
