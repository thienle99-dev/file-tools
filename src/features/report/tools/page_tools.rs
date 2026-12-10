//! Report page tool group.

use super::common::*;
use super::*;
use crate::features::report::*;
use serde_json::Value;

#[tool_router(router = tool_router_report_pages, vis = "pub(crate)")]
impl FileToolsServer {
    #[tool(
        description = "List report pages in a loaded PBIX session, including internal name, display name, ordinal, active flag and visual/filter counts."
    )]
    async fn list_report_pages(
        &self,
        Parameters(p): Parameters<ReportSessionParams>,
    ) -> Json<Value> {
        archive_result(layout_doc(&self.pbix, &p.session_id).and_then(|doc| list_pages(&doc)))
    }

    #[tool(
        description = "Return one report page with its settings, filters and visual summaries. Accepts the internal page name, display name or index."
    )]
    async fn get_report_page(&self, Parameters(p): Parameters<ReportPageParams>) -> Json<Value> {
        archive_result(
            layout_doc(&self.pbix, &p.session_id).and_then(|doc| get_page(&doc, &p.page)),
        )
    }

    #[tool(description = "Set a report page canvas size in pixels. Previews unless dry_run=false.")]
    async fn resize_report_page(
        &self,
        Parameters(p): Parameters<ResizeReportPageParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            resize_report_page(doc, &p.page, p.width, p.height)
        }))
    }

    #[tool(
        description = "Set the page's Power BI-compatible background array in section.config.background. Previews unless dry_run=false."
    )]
    async fn set_page_background(
        &self,
        Parameters(p): Parameters<SetPageBackgroundParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            set_page_background(doc, &p.page, &p.background)
        }))
    }

    #[tool(
        description = "Snap every visual, or selected visuals, to the nearest grid point. Previews unless dry_run=false."
    )]
    async fn snap_visuals_to_grid(
        &self,
        Parameters(p): Parameters<SnapVisualsToGridParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            snap_visuals_to_grid(doc, &p.page, p.visuals.as_deref(), p.grid_size)
        }))
    }

    #[tool(
        description = "Give selected visuals a common width and height; omitted dimensions come from the first visual. Previews unless dry_run=false."
    )]
    async fn equalize_visual_sizes(
        &self,
        Parameters(p): Parameters<EqualizeVisualSizesParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            equalize_visual_sizes(doc, &p.page, &p.visuals, p.width, p.height)
        }))
    }

    #[tool(
        description = "Lay selected visuals out in horizontal or vertical order with a fixed gap. The first visual anchors the sequence. Previews unless dry_run=false."
    )]
    async fn set_visual_spacing(
        &self,
        Parameters(p): Parameters<SetVisualSpacingParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            set_visual_spacing(
                doc,
                &p.page,
                &p.visuals,
                &p.direction,
                p.spacing,
                p.start_x,
                p.start_y,
            )
        }))
    }

    #[tool(
        description = "Uniformly scale and reposition selected visuals so their bounding box fits the page with a margin. Previews unless dry_run=false."
    )]
    async fn fit_visuals_to_page(
        &self,
        Parameters(p): Parameters<FitVisualsToPageParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            fit_visuals_to_page(doc, &p.page, p.visuals.as_deref(), p.margin.unwrap_or(24.0))
        }))
    }

    #[tool(
        description = "Create a portable JSON layout template from a page's canvas size and visual geometry. Save the returned template and pass it to apply_layout_template."
    )]
    async fn create_layout_template(
        &self,
        Parameters(p): Parameters<CreateLayoutTemplateParams>,
    ) -> Json<Value> {
        archive_result(
            layout_doc(&self.pbix, &p.session_id).and_then(|doc| {
                create_layout_template(&doc, &p.page, &p.name, p.visuals.as_deref())
            }),
        )
    }

    #[tool(
        description = "Apply a portable template returned by create_layout_template to visuals with matching names. Previews unless dry_run=false."
    )]
    async fn apply_layout_template(
        &self,
        Parameters(p): Parameters<ApplyLayoutTemplateParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            apply_layout_template(doc, &p.page, &p.template, p.scale_to_page.unwrap_or(false))
        }))
    }

    #[tool(
        description = "Check one page for invalid geometry, canvas overflow and visible visual overlaps."
    )]
    async fn validate_report_layout(
        &self,
        Parameters(p): Parameters<ValidateReportLayoutParams>,
    ) -> Json<Value> {
        archive_result(
            layout_doc(&self.pbix, &p.session_id)
                .and_then(|doc| validate_report_layout(&doc, &p.page)),
        )
    }

    #[tool(
        description = "Render one report page as an SVG wireframe. Visual labels are XML-escaped and can be disabled."
    )]
    async fn render_report_wireframe(
        &self,
        Parameters(p): Parameters<RenderReportWireframeParams>,
    ) -> Json<Value> {
        archive_result(layout_doc(&self.pbix, &p.session_id).and_then(|doc| {
            render_report_wireframe(&doc, &p.page, p.include_labels.unwrap_or(true))
        }))
    }

    #[tool(
        description = "Rename a report page display name. Page names stay stable so bookmark references remain valid. Previews unless dry_run=false."
    )]
    async fn rename_report_page(
        &self,
        Parameters(p): Parameters<RenameReportPageParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            rename_page(doc, &p.page, &p.display_name)
        }))
    }

    #[tool(
        description = "Reorder every report page. Supply all internal or display names once; ordinals and the active page index are updated. Previews unless dry_run=false."
    )]
    async fn reorder_report_pages(
        &self,
        Parameters(p): Parameters<ReorderReportPagesParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            reorder_pages(doc, &p.order)
        }))
    }

    #[tool(
        description = "Duplicate a report page with a new internal name and insert it after the original. Previews unless dry_run=false."
    )]
    async fn duplicate_report_page(
        &self,
        Parameters(p): Parameters<DuplicateReportPageParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            duplicate_page(doc, &p.page, p.display_name.as_deref())
        }))
    }

    #[tool(
        description = "Delete a report page, renumber the remaining pages and remove pods bound to it. The last page cannot be deleted. Previews unless dry_run=false."
    )]
    async fn delete_report_page(
        &self,
        Parameters(p): Parameters<DeleteReportPageParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            delete_page(doc, &p.page)
        }))
    }
}
