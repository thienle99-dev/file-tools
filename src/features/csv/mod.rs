//! CSV feature: adapter, service, engine, session, history and auto-save.

pub mod analysis;
pub mod autosave;
pub mod engine;
pub mod history;
pub mod service;
pub mod session;
pub mod tools;

use crate::server::ToolRegistration;

/// Derive registrations from the MCP tool router so startup collision checks
/// cannot drift from the callable API. Workbook routes are owned by the Excel
/// feature and are registered there.
pub fn registrations() -> Vec<ToolRegistration> {
    let workbook_names = crate::features::excel::registrations()
        .into_iter()
        .map(|registration| registration.name)
        .collect::<std::collections::HashSet<_>>();
    let text_names = [
        "read_text_file",
        "write_text_file",
        "append_text_file",
        "get_markdown_outline",
        "read_markdown_section",
        "check_markdown_links",
        "get_markdown_links",
        "validate_markdown_headings",
        "generate_markdown_toc",
        "validate_markdown_images",
        "extract_markdown_tables",
        "get_markdown_references",
        "search_markdown",
        "list_files",
        "read_file_lines",
        "apply_file_patch",
        "search_files",
        "diff_files",
        "get_file_info",
        "create_directory",
        "copy_file",
        "move_file",
        "delete_file",
        "read_file_bytes",
        "find_files_by_content",
        "batch_read_files",
        "batch_apply_patches",
        "get_directory_tree",
        "archive_files",
        "replace_markdown_section",
    ]
    .into_iter()
    .collect::<std::collections::HashSet<_>>();

    let structured_names = [
        "read_json",
        "query_json",
        "patch_json",
        "validate_json",
        "format_json",
        "diff_json",
        "read_xml",
        "patch_xml",
    ]
    .into_iter()
    .collect::<std::collections::HashSet<_>>();
    let pbix_names = [
        "load_pbix",
        "get_pbix_info",
        "extract_pbix",
        "read_pbix_component",
        "patch_pbix_component",
        "validate_pbix",
        "save_pbix",
        "close_pbix",
    ]
    .into_iter()
    .collect::<std::collections::HashSet<_>>();
    let report_names = [
        "list_report_pages",
        "get_report_page",
        "rename_report_page",
        "reorder_report_pages",
        "duplicate_report_page",
        "delete_report_page",
        "list_report_visuals",
        "get_visual_info",
        "get_visual_fields",
        "get_visual_position",
        "set_visual_position",
        "resize_visual",
        "create_visual",
        "delete_visual",
        "duplicate_visual",
        "copy_visual_to_page",
        "change_visual_type",
        "set_visual_fields",
        "set_visual_sort",
        "set_visual_visibility",
        "set_visual_z_order",
        "group_visuals",
        "ungroup_visuals",
        "lock_visuals",
        "update_visual_title",
        "update_visual_properties",
        "get_visual_format",
        "set_visual_format",
        "copy_visual_format",
        "reset_visual_format",
        "set_visual_colors",
        "set_visual_background",
        "set_visual_border",
        "set_visual_labels",
        "set_visual_axes",
        "set_visual_legend",
        "set_visual_tooltip",
        "batch_format_visuals",
        "get_report_filters",
        "update_report_filters",
        "get_report_theme",
        "set_report_theme",
        "list_report_bookmarks",
        "get_report_dependencies",
    ]
    .into_iter()
    .collect::<std::collections::HashSet<_>>();

    crate::features::csv::tools::CsvServer::registered_tool_names()
        .into_iter()
        .filter_map(|name| {
            if workbook_names.contains(&name) {
                return None;
            }
            let feature = if pbix_names.contains(name.as_str()) {
                "pbix"
            } else if report_names.contains(name.as_str()) {
                "report"
            } else if structured_names.contains(name.as_str()) {
                "structured"
            } else if text_names.contains(name.as_str()) {
                "text"
            } else {
                "csv"
            };
            Some(ToolRegistration {
                name,
                feature: feature.into(),
            })
        })
        .collect()
}
