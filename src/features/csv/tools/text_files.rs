//! text_files tool group.

use super::*;

#[tool_router(router = tool_router_text_files, vis = "pub(crate)")]
impl CsvServer {
    #[tool(description = "Read a UTF-8 text file, including Markdown files.")]
    fn read_text_file(&self, Parameters(p): Parameters<TextPathParams>) -> Json<serde_json::Value> {
        match crate::features::text::read(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
        ) {
            Ok(content) => {
                Json(serde_json::json!({"success":true,"file_path":p.file_path,"content":content}))
            }
            Err(e) => Json(
                serde_json::json!({"success":false,"error":e,"code":e.split(':').next().unwrap_or("io_error")}),
            ),
        }
    }

    #[tool(description = "Create or overwrite a UTF-8 text file, including Markdown files.")]
    fn write_text_file(
        &self,
        Parameters(p): Parameters<WriteTextParams>,
    ) -> Json<serde_json::Value> {
        if p.content.len() as u64 > self.info.max_file_size_bytes {
            return Json(
                serde_json::json!({"success":false,"error":"file_too_large","code":"file_too_large"}),
            );
        }
        match crate::features::text::write(
            &self.coordinator,
            std::path::Path::new(&p.file_path),
            &p.content,
        ) {
            Ok(()) => Json(
                serde_json::json!({"success":true,"file_path":p.file_path,"bytes":p.content.len()}),
            ),
            Err(e) => Json(serde_json::json!({"success":false,"error":e,"code":"io_error"})),
        }
    }

    #[tool(description = "Append UTF-8 text to a file, creating it if missing.")]
    fn append_text_file(
        &self,
        Parameters(p): Parameters<WriteTextParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::append(
            &self.coordinator,
            std::path::Path::new(&p.file_path),
            &p.content,
            self.info.max_file_size_bytes,
        ) {
            Ok(()) => Json(
                serde_json::json!({"success":true,"file_path":p.file_path,"bytes":p.content.len()}),
            ),
            Err(e) => Json(serde_json::json!({"success":false,"error":e,"code":"file_error"})),
        }
    }

    #[tool(description = "List Markdown ATX headings, their levels, and 1-based line numbers.")]
    fn get_markdown_outline(
        &self,
        Parameters(p): Parameters<TextPathParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::markdown_outline(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
        ) {
            Ok(headings) => Json(
                serde_json::json!({"success":true,"file_path":p.file_path,"headings":headings.iter().map(|h| serde_json::json!({"level":h.level,"title":h.title,"line":h.line})).collect::<Vec<_>>()}),
            ),
            Err(e) => Json(
                serde_json::json!({"success":false,"error":e,"code":e.split(':').next().unwrap_or("io_error")}),
            ),
        }
    }

    #[tool(
        description = "Read the body under a Markdown heading, up to the next heading of the same or higher level."
    )]
    fn read_markdown_section(
        &self,
        Parameters(p): Parameters<MarkdownSectionParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::markdown_section(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
            &p.heading,
            p.occurrence,
        ) {
            Ok(content) => Json(
                serde_json::json!({"success":true,"file_path":p.file_path,"heading":p.heading,"content":content}),
            ),
            Err(e) => Json(
                serde_json::json!({"success":false,"error":e,"code":e.split(':').next().unwrap_or("io_error")}),
            ),
        }
    }

    #[tool(
        description = "Check relative inline Markdown links in a file or directory; directories are searched recursively."
    )]
    fn check_markdown_links(
        &self,
        Parameters(p): Parameters<TextPathParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::check_markdown_links(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
        ) {
            Ok(links) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "valid": links.is_empty(),
                "broken_links": links,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(
        description = "List inline Markdown links, including valid and external links, with source file and line."
    )]
    fn get_markdown_links(
        &self,
        Parameters(p): Parameters<TextPathParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::markdown_links(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
        ) {
            Ok(links) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "links": links,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(
        description = "Report duplicate heading titles, multiple H1 headings, and skipped heading levels with line numbers."
    )]
    fn validate_markdown_headings(
        &self,
        Parameters(p): Parameters<TextPathParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::validate_markdown_headings(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
        ) {
            Ok(issues) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "valid": issues.is_empty(),
                "issues": issues,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(
        description = "Generate a Markdown table of contents from headings without modifying the file."
    )]
    fn generate_markdown_toc(
        &self,
        Parameters(p): Parameters<TextPathParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::generate_markdown_toc(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
        ) {
            Ok(toc) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "toc": toc,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(
        description = "Find inline Markdown images with missing alt text or missing local targets."
    )]
    fn validate_markdown_images(
        &self,
        Parameters(p): Parameters<TextPathParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::validate_markdown_images(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
        ) {
            Ok(issues) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "valid": issues.is_empty(),
                "issues": issues,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(description = "Extract Markdown pipe tables into headers and rows.")]
    fn extract_markdown_tables(
        &self,
        Parameters(p): Parameters<TextPathParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::extract_markdown_tables(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
        ) {
            Ok(tables) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "tables": tables,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(
        description = "List Markdown reference definitions and report reference-style links without definitions."
    )]
    fn get_markdown_references(
        &self,
        Parameters(p): Parameters<TextPathParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::get_markdown_references(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
        ) {
            Ok(report) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "report": report,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }

    #[tool(
        description = "Search Markdown literal text in a file or recursively in a directory; defaults to case-insensitive and returns at most 200 matches."
    )]
    fn search_markdown(
        &self,
        Parameters(p): Parameters<SearchMarkdownParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::search_markdown(
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
            &p.query,
            p.case_sensitive.unwrap_or(false),
            p.max_results.unwrap_or(200),
        ) {
            Ok(result) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "matches": result.matches,
                "truncated": result.truncated,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }
    #[tool(
        description = "Replace the body under a Markdown heading while preserving the heading and the rest of the file."
    )]
    fn replace_markdown_section(
        &self,
        Parameters(p): Parameters<ReplaceMarkdownSectionParams>,
    ) -> Json<serde_json::Value> {
        match crate::features::text::replace_markdown_section(
            &self.coordinator,
            std::path::Path::new(&p.file_path),
            self.info.max_file_size_bytes,
            &p.heading,
            p.occurrence,
            &p.content,
        ) {
            Ok(()) => Json(serde_json::json!({
                "success": true,
                "file_path": p.file_path,
                "heading": p.heading,
            })),
            Err(e) => Json(serde_json::json!({
                "success": false,
                "error": e,
                "code": e.split(':').next().unwrap_or("io_error"),
            })),
        }
    }
}
