//! Report theme and bookmark tool group.

use super::common::*;
use super::*;
use crate::features::report::*;
use serde_json::Value;

#[tool_router(router = tool_router_report_theme, vis = "pub(crate)")]
impl FileToolsServer {
    #[tool(
        description = "Return the active, base and custom theme plus theme resources available in the PBIX package."
    )]
    async fn get_report_theme(
        &self,
        Parameters(p): Parameters<ReportSessionParams>,
    ) -> Json<Value> {
        archive_result((|| {
            let doc = layout_doc(&self.pbix, &p.session_id)?;
            let available = available_themes(&self.pbix, &p.session_id)?;
            theme_info(&doc, &available)
        })())
    }

    #[tool(
        description = "Switch the report custom theme to a theme available in the package, updating both the theme collection and top-level theme. Previews unless dry_run=false."
    )]
    async fn set_report_theme(
        &self,
        Parameters(p): Parameters<SetReportThemeParams>,
    ) -> Json<Value> {
        archive_result((|| {
            let available = available_themes(&self.pbix, &p.session_id)?;
            mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
                set_theme(doc, &p.theme, &available)
            })
        })())
    }

    #[tool(
        description = "List report bookmarks as a flat tree with parent/depth, target page, hidden visuals and visual override counts."
    )]
    async fn list_report_bookmarks(
        &self,
        Parameters(p): Parameters<ReportSessionParams>,
    ) -> Json<Value> {
        archive_result(layout_doc(&self.pbix, &p.session_id).and_then(|doc| bookmarks(&doc)))
    }
}
