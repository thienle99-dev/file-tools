//! structured_file XML tool group.

use super::*;

#[tool_router(router = tool_router_structured_xml, vis = "pub(crate)")]
impl FileToolsServer {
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
