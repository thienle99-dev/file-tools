//! Multi-sheet Excel workbook sessions and XLSX persistence.

use crate::server::ToolRegistration;

mod cells;
mod compare;
mod formulas;
mod io;
mod manager;
mod types;

#[cfg(test)]
mod tests;

pub use manager::WorkbookManager;
pub use types::{
    CellFormat, CellFormatPatch, SheetProtection, SheetProtectionState, SheetVisibility,
    WorkbookSheet, WorkbookSnapshot,
};

pub fn registrations() -> Vec<ToolRegistration> {
    [
        "load_excel",
        "create_excel",
        "get_workbook_info",
        "save_excel",
        "export_excel",
        "close_excel",
        "clone_workbook",
        "compare_workbooks",
        "list_sheets",
        "get_sheet_info",
        "create_sheet",
        "delete_sheet",
        "rename_sheet",
        "copy_sheet",
        "move_sheet",
        "set_sheet_visibility",
        "protect_sheet",
        "unprotect_sheet",
        "read_cell",
        "write_cell",
        "read_range",
        "write_range",
        "clear_range",
        "copy_range",
        "move_range",
        "find_cells",
        "replace_cells",
        "merge_cells",
        "unmerge_cells",
        "get_used_range",
        "insert_excel_rows",
        "delete_excel_rows",
        "insert_excel_columns",
        "delete_excel_columns",
        "set_row_height",
        "set_column_width",
        "set_row_visibility",
        "set_column_visibility",
        "format_range",
        "get_cell_format",
        "set_number_format",
        "auto_fit_columns",
        "set_conditional_formatting",
        "set_freeze_panes",
        "set_page_layout",
        "set_print_area",
        "set_formula",
        "get_formulas",
        "validate_formulas",
        "calculate_workbook",
        "get_formula_dependencies",
        "fill_formula",
    ]
    .into_iter()
    .map(|name| ToolRegistration {
        name: name.to_string(),
        feature: "excel".to_string(),
    })
    .collect()
}
