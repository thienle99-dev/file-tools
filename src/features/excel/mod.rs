//! Multi-sheet Excel workbook sessions and XLSX persistence.

use crate::server::ToolRegistration;

mod compare;
mod io;
mod manager;
mod types;

#[cfg(test)]
mod tests;

pub use manager::WorkbookManager;
pub use types::{
    SheetProtection, SheetProtectionState, SheetVisibility, WorkbookSheet, WorkbookSnapshot,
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
    ]
    .into_iter()
    .map(|name| ToolRegistration {
        name: name.to_string(),
        feature: "excel".to_string(),
    })
    .collect()
}
