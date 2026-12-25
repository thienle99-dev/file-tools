//! Multi-sheet Excel workbook sessions and XLSX persistence.

use crate::server::ToolRegistration;

mod bridge;
mod cells;
mod compare;
mod formulas;
mod io;
mod manager;
mod ooxml;
pub mod tools;
mod types;
mod validate;

#[cfg(test)]
mod tests;

pub use manager::WorkbookManager;
pub use types::{
    CellFormat, CellFormatPatch, SheetProtection, SheetProtectionState, SheetVisibility,
    WorkbookSheet, WorkbookSnapshot,
};

pub fn registrations() -> Vec<ToolRegistration> {
    crate::server::registrations_for(
        tools::router()
            .list_all()
            .into_iter()
            .map(|tool| tool.name.to_string()),
        "excel",
    )
}
