//! CSV feature: adapter, service, engine, session, history and auto-save.

pub mod autosave;
pub mod engine;
pub mod history;
pub mod inspection;
pub mod service;
pub mod session;
pub mod tools;

use crate::server::ToolRegistration;

/// Register the CSV feature's tools.
///
/// Phase 1 only has `health_check` and `get_server_info`; the remaining groups
/// from the compatibility matrix are added incrementally.
pub fn registrations() -> Vec<ToolRegistration> {
    vec![
        ToolRegistration {
            name: "health_check".to_string(),
            feature: "csv".to_string(),
        },
        ToolRegistration {
            name: "get_server_info".to_string(),
            feature: "csv".to_string(),
        },
        ToolRegistration {
            name: "preview_data".into(),
            feature: "csv".into(),
        },
        ToolRegistration {
            name: "get_schema".into(),
            feature: "csv".into(),
        },
        ToolRegistration {
            name: "describe_data".into(),
            feature: "csv".into(),
        },
        ToolRegistration {
            name: "get_unique_values".into(),
            feature: "csv".into(),
        },
        ToolRegistration {
            name: "profile_data".into(),
            feature: "csv".into(),
        },
        ToolRegistration {
            name: "read_text_file".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "write_text_file".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "append_text_file".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "get_markdown_outline".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "read_markdown_section".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "check_markdown_links".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "get_markdown_links".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "validate_markdown_headings".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "generate_markdown_toc".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "validate_markdown_images".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "extract_markdown_tables".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "get_markdown_references".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "search_markdown".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "list_files".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "read_file_lines".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "apply_file_patch".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "search_files".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "diff_files".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "get_file_info".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "create_directory".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "copy_file".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "move_file".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "delete_file".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "read_file_bytes".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "find_files_by_content".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "batch_read_files".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "batch_apply_patches".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "get_directory_tree".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "archive_files".into(),
            feature: "text".into(),
        },
        ToolRegistration {
            name: "replace_markdown_section".into(),
            feature: "text".into(),
        },
    ]
}
