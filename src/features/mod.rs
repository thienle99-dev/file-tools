//! Feature modules and the application-wide tool registration list.

pub(crate) mod adapter;
pub mod csv;
pub mod excel;
pub mod filesystem;
pub mod pbix;
pub mod pdf;
pub mod powerbi_model;
pub mod report;
pub mod structured;
pub mod text;

use crate::server::ToolRegistration;

pub fn registrations() -> Vec<ToolRegistration> {
    [
        csv::registrations(),
        excel::registrations(),
        filesystem::registrations(),
        pbix::registrations(),
        pdf::registrations(),
        powerbi_model::registrations(),
        report::registrations(),
        structured::registrations(),
        text::registrations(),
    ]
    .concat()
}
