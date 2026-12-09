//! pdf tool group.

use super::*;

fn pdf_error(error: crate::features::pdf::document::PdfError) -> serde_json::Value {
    serde_json::json!({
        "success": false,
        "error": error.to_string(),
        "code": error.code(),
    })
}

#[tool_router(router = tool_router_pdf, vis = "pub(crate)")]
impl CsvServer {
    #[tool(
        description = "Inspect a PDF: version, page count, encryption flag and document metadata."
    )]
    fn pdf_info(&self, Parameters(p): Parameters<PdfPathParams>) -> Json<serde_json::Value> {
        match crate::features::pdf::document::pdf_info(
            &self.fs_guard,
            &p.path,
            self.info.max_file_size_bytes,
        ) {
            Ok(info) => Json(serde_json::json!({"success": true, "info": info})),
            Err(error) => Json(pdf_error(error)),
        }
    }

    #[tool(
        description = "Extract text from a PDF, whole document or selected pages. Reports truncated when the character limit is hit."
    )]
    fn extract_pdf_text(
        &self,
        Parameters(p): Parameters<ExtractPdfTextParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::pdf::document::extract_text(
            &self.fs_guard,
            &p.path,
            p.pages.as_deref(),
            p.max_chars,
            self.info.max_file_size_bytes,
        ) {
            Ok(result) => Json(serde_json::json!({
                "success": true,
                "path": result.path,
                "pages": result.pages,
                "total_chars": result.total_chars,
                "truncated": result.truncated,
            })),
            Err(error) => Json(pdf_error(error)),
        }
    }

    #[tool(
        description = "Search a PDF's text layer for a query and return matching pages with snippets."
    )]
    fn search_pdf_text(
        &self,
        Parameters(p): Parameters<SearchPdfTextParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::pdf::document::search_text(
            &self.fs_guard,
            &p.path,
            &p.query,
            p.case_sensitive.unwrap_or(false),
            p.max_results,
            p.context_chars,
            self.info.max_file_size_bytes,
        ) {
            Ok(result) => Json(serde_json::json!({
                "success": true,
                "path": result.path,
                "query": result.query,
                "matches": result.matches,
                "total_matches": result.total_matches,
                "truncated": result.truncated,
            })),
            Err(error) => Json(pdf_error(error)),
        }
    }
}
