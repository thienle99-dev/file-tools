//! Report filter and interaction tool group.

use super::common::*;
use super::*;
use crate::features::report::*;
use serde_json::Value;

#[tool_router(router = tool_router_report_filters, vis = "pub(crate)")]
impl FileToolsServer {
    #[tool(
        description = "Read filters at report, page, visual or all scope. Scope defaults to report; page and visual scopes require their identifiers."
    )]
    async fn get_report_filters(
        &self,
        Parameters(p): Parameters<GetReportFiltersParams>,
    ) -> Json<Value> {
        archive_result(layout_doc(&self.pbix, &p.session_id).and_then(|doc| filters(&doc, &p)))
    }

    #[tool(
        description = "Replace the filter array at report, page or visual scope. Filters are stored back as the layout's stringified array. Previews unless dry_run=false."
    )]
    async fn update_report_filters(
        &self,
        Parameters(p): Parameters<UpdateReportFiltersParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            update_filters(doc, &p)
        }))
    }

    #[tool(
        description = "Append one Power BI-compatible filter object to report-level filters. Previews unless dry_run=false."
    )]
    async fn add_report_filter(
        &self,
        Parameters(p): Parameters<AddReportFilterParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            add_report_filter(doc, &p.filter)
        }))
    }

    #[tool(
        description = "Remove one report-level filter by its name or zero-based index. Previews unless dry_run=false."
    )]
    async fn remove_report_filter(
        &self,
        Parameters(p): Parameters<RemoveReportFilterParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            remove_report_filter(doc, p.filter_name.as_deref(), p.index)
        }))
    }

    #[tool(
        description = "Replace page-level filters with a compatible legacy Report/Layout filter array. Previews unless dry_run=false."
    )]
    async fn set_page_filters(
        &self,
        Parameters(p): Parameters<SetPageFiltersParams>,
    ) -> Json<Value> {
        let update = UpdateReportFiltersParams {
            session_id: p.session_id,
            scope: "page".into(),
            filters: p.filters,
            page: Some(p.page),
            visual: None,
            dry_run: p.dry_run,
        };
        archive_result(mutate_report(
            &self.pbix,
            &update.session_id,
            update.dry_run,
            |doc| update_filters(doc, &update),
        ))
    }

    #[tool(
        description = "Replace one visual's filters with a compatible legacy Report/Layout filter array. Previews unless dry_run=false."
    )]
    async fn set_visual_filters(
        &self,
        Parameters(p): Parameters<SetVisualFiltersParams>,
    ) -> Json<Value> {
        let update = UpdateReportFiltersParams {
            session_id: p.session_id,
            scope: "visual".into(),
            filters: p.filters,
            page: Some(p.page),
            visual: Some(p.visual),
            dry_run: p.dry_run,
        };
        archive_result(mutate_report(
            &self.pbix,
            &update.session_id,
            update.dry_run,
            |doc| update_filters(doc, &update),
        ))
    }

    #[tool(
        description = "Clear filters at report, page, visual or all scopes. Page and visual scopes require their identifiers. Previews unless dry_run=false."
    )]
    async fn clear_filters(&self, Parameters(p): Parameters<ClearFiltersParams>) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            clear_filters(doc, &p.scope, p.page.as_deref(), p.visual.as_deref())
        }))
    }

    #[tool(
        description = "Read the page's visualInteractions overrides. An empty array means visuals use default interaction behavior."
    )]
    async fn get_visual_interactions(
        &self,
        Parameters(p): Parameters<GetVisualInteractionsParams>,
    ) -> Json<Value> {
        archive_result(
            layout_doc(&self.pbix, &p.session_id)
                .and_then(|doc| get_visual_interactions(&doc, &p.page)),
        )
    }

    #[tool(
        description = "Replace page visualInteractions using source/target/type entries: Default, DataFilter, HighlightFilter or NoFilter. Previews unless dry_run=false."
    )]
    async fn set_visual_interactions(
        &self,
        Parameters(p): Parameters<SetVisualInteractionsParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            set_visual_interactions(doc, &p.page, &p.interactions)
        }))
    }

    #[tool(description = "Read a slicer's syncGroup and visibility state.")]
    async fn get_slicer_sync(&self, Parameters(p): Parameters<GetSlicerSyncParams>) -> Json<Value> {
        archive_result(
            layout_doc(&self.pbix, &p.session_id)
                .and_then(|doc| get_slicer_sync(&doc, &p.page, &p.visual)),
        )
    }

    #[tool(
        description = "Assign slicers on multiple pages to one syncGroup; optional visible values control each copy's page visibility. Previews unless dry_run=false."
    )]
    async fn set_slicer_sync(&self, Parameters(p): Parameters<SetSlicerSyncParams>) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            set_slicer_sync(doc, &p)
        }))
    }

    #[tool(
        description = "Set drillthrough filters and a matching Report/Layout pod binding on a target page. Provide the complete compatible filter and pod payloads. Previews unless dry_run=false."
    )]
    async fn set_drillthrough_fields(
        &self,
        Parameters(p): Parameters<SetDrillthroughFieldsParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            set_drillthrough_fields(doc, &p.page, &p.fields, &p.pod)
        }))
    }
}
