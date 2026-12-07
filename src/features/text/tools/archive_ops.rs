//! archive_ops tool group.

use super::*;

#[tool_router(router = tool_router_archive_ops, vis = "pub(crate)")]
impl CsvServer {
    #[tool(description = "Inspect a bounded ZIP or Office package archive and infer its format.")]
    fn inspect_archive(
        &self,
        Parameters(p): Parameters<InspectArchiveParams>,
    ) -> Json<serde_json::Value> {
        archive_result(crate::features::text::inspect_archive(
            std::path::Path::new(&p.archive_path),
        ))
    }

    #[tool(description = "List validated entries in a bounded ZIP or Office package archive.")]
    fn list_archive_entries(
        &self,
        Parameters(p): Parameters<ListArchiveEntriesParams>,
    ) -> Json<serde_json::Value> {
        archive_result(crate::features::text::list_archive_entries(
            std::path::Path::new(&p.archive_path),
        ))
    }

    #[tool(
        description = "Safely extract a ZIP archive with path traversal and symlink checks; defaults to preview."
    )]
    fn extract_archive(
        &self,
        Parameters(p): Parameters<ExtractArchiveParams>,
    ) -> Json<serde_json::Value> {
        archive_result(crate::features::text::extract_archive(
            &self.coordinator,
            std::path::Path::new(&p.archive_path),
            std::path::Path::new(&p.destination_directory),
            self.info.max_file_size_bytes,
            p.dry_run.unwrap_or(true),
        ))
    }

    #[tool(description = "Extract one validated archive file atomically.")]
    fn extract_archive_entry(
        &self,
        Parameters(p): Parameters<ExtractArchiveEntryParams>,
    ) -> Json<serde_json::Value> {
        archive_result(crate::features::text::extract_archive_entry(
            &self.coordinator,
            std::path::Path::new(&p.archive_path),
            &p.entry_path,
            std::path::Path::new(&p.destination_path),
            p.overwrite.unwrap_or(false),
        ))
    }

    #[tool(
        description = "Read one archive entry; UTF-8 is returned as text and binary data as hex, capped at 4 MiB."
    )]
    fn read_archive_entry(
        &self,
        Parameters(p): Parameters<ReadArchiveEntryParams>,
    ) -> Json<serde_json::Value> {
        archive_result(crate::features::text::read_archive_entry(
            std::path::Path::new(&p.archive_path),
            &p.entry_path,
            p.max_bytes.unwrap_or(self.info.max_file_size_bytes),
        ))
    }

    #[tool(
        description = "Replace one file entry and atomically rebuild a validated ZIP archive; defaults to preview."
    )]
    fn replace_archive_entry(
        &self,
        Parameters(p): Parameters<ReplaceArchiveEntryParams>,
    ) -> Json<serde_json::Value> {
        let decoded = match p.encoding.as_deref().unwrap_or("utf-8") {
            "utf-8" => Ok(p.content.into_bytes()),
            "hex" => decode_hex(&p.content),
            _ => Err("invalid_encoding: expected utf-8 or hex".to_string()),
        };
        match decoded {
            Ok(content) => archive_result(crate::features::text::replace_archive_entry(
                &self.coordinator,
                std::path::Path::new(&p.archive_path),
                &p.entry_path,
                &content,
                p.dry_run.unwrap_or(true),
            )),
            Err(e) => Json(
                serde_json::json!({"success":false,"error":e,"code":error_code_from_message(&e)}),
            ),
        }
    }

    #[tool(
        description = "Pack files from a directory into a ZIP archive, preserving relative paths; defaults to preview."
    )]
    fn pack_archive(
        &self,
        Parameters(p): Parameters<PackArchiveParams>,
    ) -> Json<serde_json::Value> {
        archive_result(crate::features::text::pack_archive(
            &self.coordinator,
            std::path::Path::new(&p.source_directory),
            std::path::Path::new(&p.archive_path),
            p.recursive.unwrap_or(true),
            p.dry_run.unwrap_or(true),
            p.overwrite.unwrap_or(false),
        ))
    }

    #[tool(description = "Compare two bounded archives by entry name, size and CRC.")]
    fn compare_archives(
        &self,
        Parameters(p): Parameters<CompareArchivesParams>,
    ) -> Json<serde_json::Value> {
        archive_result(crate::features::text::compare_archives(
            std::path::Path::new(&p.left_path),
            std::path::Path::new(&p.right_path),
        ))
    }
}
