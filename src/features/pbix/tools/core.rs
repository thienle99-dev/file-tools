//! PBIX core tool group.

use super::*;
use crate::features::pbix::*;

const MAX_COMPONENT_READ_BYTES: u64 = 4 * 1024 * 1024;

#[tool_router(router = tool_router_pbix, vis = "pub(crate)")]
impl FileToolsServer {
    #[tool(
        description = "Load a PBIX ZIP package into a session. Package and uncompressed contents are bounded by the configured file size limit."
    )]
    async fn load_pbix(
        &self,
        Parameters(p): Parameters<LoadPbixParams>,
    ) -> Json<serde_json::Value> {
        archive_result(
            self.pbix
                .load(std::path::Path::new(&p.path), self.info.max_file_size_bytes),
        )
    }

    #[tool(
        description = "Return PBIX package metadata and supported operations. DataModel remains opaque; supported text patches are Report, Metadata, and DiagramLayout."
    )]
    async fn get_pbix_info(
        &self,
        Parameters(p): Parameters<PbixSessionParams>,
    ) -> Json<serde_json::Value> {
        archive_result(self.pbix.info(&p.session_id))
    }

    #[tool(
        description = "Extract PBIX package components into a destination directory. Existing files are never overwritten."
    )]
    async fn extract_pbix(
        &self,
        Parameters(p): Parameters<ExtractPbixParams>,
    ) -> Json<serde_json::Value> {
        archive_result(
            self.pbix
                .extract(&p.session_id, std::path::Path::new(&p.destination)),
        )
    }

    #[tool(description = "Read a PBIX component as UTF-8 text or base64, limited to 4 MiB.")]
    async fn read_pbix_component(
        &self,
        Parameters(p): Parameters<ReadPbixComponentParams>,
    ) -> Json<serde_json::Value> {
        archive_result(
            self.pbix
                .read(&p.session_id, &p.component, MAX_COMPONENT_READ_BYTES),
        )
    }

    #[tool(
        description = "Replace the full contents of an existing UTF-8 Report, Metadata, or DiagramLayout component. Binary and DataModel components cannot be patched."
    )]
    async fn patch_pbix_component(
        &self,
        Parameters(p): Parameters<PatchPbixComponentParams>,
    ) -> Json<serde_json::Value> {
        archive_result(self.pbix.patch(
            &p.session_id,
            &p.component,
            &p.content,
            self.info.max_file_size_bytes,
        ))
    }

    #[tool(
        description = "Validate PBIX ZIP structure and required package markers: [Content_Types].xml, Version, and DataModel."
    )]
    async fn validate_pbix(
        &self,
        Parameters(p): Parameters<PbixSessionParams>,
    ) -> Json<serde_json::Value> {
        archive_result(self.pbix.validate(&p.session_id))
    }

    #[tool(
        description = "Save the session as a new PBIX file. The source path cannot be overwritten and existing output files are refused."
    )]
    async fn save_pbix(
        &self,
        Parameters(p): Parameters<SavePbixParams>,
    ) -> Json<serde_json::Value> {
        let output = std::path::Path::new(&p.output_path);
        if output.exists() {
            return Json(
                serde_json::json!({"success":false,"error":"destination_exists: choose a new output path","code":"destination_exists"}),
            );
        }
        archive_result(self.pbix.save(&p.session_id, output, &self.coordinator))
    }

    #[tool(description = "Close a PBIX session and release its in-memory package contents.")]
    async fn close_pbix(
        &self,
        Parameters(p): Parameters<PbixSessionParams>,
    ) -> Json<serde_json::Value> {
        archive_result(self.pbix.close(&p.session_id))
    }
}
