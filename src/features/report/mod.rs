//! Legacy Power BI report layout editing.
//!
//! PBIX packages store the report layout in the `Report/Layout` entry as
//! UTF-16LE JSON. The document has `sections` (pages), stringified section
//! `filters`/`config`, visual containers with stringified `config`, `query`
//! and `filters`, and bookmarks inside the report `config` string.
//!
//! All functions here operate on a parsed `serde_json::Value`; the MCP adapter
//! handles reading and atomically writing the package entry.
//!
//! The implementation is split by business group: [`dto`] holds the parameter
//! structs, [`layout`] the codec and shared document accessors, and the rest
//! one module per area (pages, visuals, fields, references, generation,
//! filters, theme). The visual and reference areas are further split by
//! capability: [`visuals`]/[`visual_position`]/[`visual_format`] and
//! [`references`]/[`reference_ops`]. This module is the facade: it re-exports
//! every item so the MCP adapters and tests keep importing from
//! `crate::features::report`.

pub(crate) mod tools;

mod dto;
mod fields;
mod filters;
mod generate;
mod layout;
mod pages;
mod reference_ops;
mod references;
mod theme;
mod visual_format;
mod visual_position;
mod visuals;

#[cfg(test)]
mod tests;

pub(crate) use dto::*;
pub(crate) use fields::*;
pub(crate) use filters::*;
pub(crate) use generate::*;
pub(crate) use layout::*;
pub(crate) use pages::*;
pub(crate) use reference_ops::*;
pub(crate) use references::*;
pub(crate) use theme::*;
pub(crate) use visual_format::*;
pub(crate) use visual_position::*;
pub(crate) use visuals::*;

pub fn registrations() -> Vec<crate::server::ToolRegistration> {
    crate::server::registrations_for(
        tools::router()
            .list_all()
            .into_iter()
            .map(|tool| tool.name.to_string()),
        "report",
    )
}

pub const LAYOUT_COMPONENT: &str = "Report/Layout";
/// Guard against a hostile layout nesting more pages than we can reasonably
/// expose in one response.
pub const MAX_PAGES: usize = 500;
pub const MAX_VISUALS_PER_PAGE: usize = 5_000;
