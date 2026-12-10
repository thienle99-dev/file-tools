//! Report generation, optimization and audit tool group.

use super::common::*;
use super::*;
use crate::features::report::*;
use serde_json::Value;

#[tool_router(router = tool_router_report_generation, vis = "pub(crate)")]
impl FileToolsServer {
    #[tool(
        description = "Generate multiple report pages from JSON specifications and complete legacy visual-container templates. Requires a source page as a structural seed. Preview unless dry_run=false."
    )]
    async fn generate_dashboard(
        &self,
        Parameters(p): Parameters<GenerateDashboardParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            generate_dashboard(doc, &p.source_page, &p.pages)
        }))
    }

    #[tool(
        description = "Create one page from a JSON spec containing display_name, optional canvas/background/filters, and visual templates. Uses an existing page as a structural seed. Preview unless dry_run=false."
    )]
    async fn generate_report_page(
        &self,
        Parameters(p): Parameters<GenerateReportPageParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            generate_report_page(doc, &p.source_page, &p.spec)
        }))
    }

    #[tool(
        description = "Recommend Power BI visual types deterministically from column names, data_type values, and an optional analytical intent."
    )]
    async fn recommend_visual_types(
        &self,
        Parameters(p): Parameters<RecommendVisualTypesParams>,
    ) -> Json<Value> {
        archive_result(recommend_visual_types(&p.columns, p.intent.as_deref()))
    }

    #[tool(
        description = "Reflow every visual on one page into a uniform grid fitted to its canvas. Preview unless dry_run=false."
    )]
    async fn optimize_report_layout(
        &self,
        Parameters(p): Parameters<OptimizeReportLayoutParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            optimize_report_layout(
                doc,
                &p.page,
                p.columns,
                p.margin.unwrap_or(24.0),
                p.gap.unwrap_or(16.0),
            )
        }))
    }

    #[tool(
        description = "Apply an available theme, compatible visual format patch, and/or page background to selected pages. Preview unless dry_run=false."
    )]
    async fn apply_design_system(
        &self,
        Parameters(p): Parameters<ApplyDesignSystemParams>,
    ) -> Json<Value> {
        archive_result((|| {
            let themes = if p.theme.is_some() {
                available_themes(&self.pbix, &p.session_id)?
            } else {
                Vec::new()
            };
            mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
                apply_design_system(
                    doc,
                    p.theme.as_deref(),
                    p.visual_format.as_ref(),
                    p.page_background.as_ref(),
                    p.pages.as_deref(),
                    &themes,
                )
            })
        })())
    }

    #[tool(
        description = "Generate a portable stacked mobile layout JSON from existing report visuals. This returns a proposal and does not modify the PBIX."
    )]
    async fn generate_mobile_layout(
        &self,
        Parameters(p): Parameters<GenerateMobileLayoutParams>,
    ) -> Json<Value> {
        archive_result(layout_doc(&self.pbix, &p.session_id).and_then(|doc| {
            generate_mobile_layout(
                &doc,
                p.page.as_deref(),
                p.canvas_width.unwrap_or(360.0),
                p.margin.unwrap_or(16.0),
                p.gap.unwrap_or(12.0),
                p.visual_height.unwrap_or(240.0),
            )
        }))
    }

    #[tool(
        description = "Heuristically audit missing visual titles/alt-text-like fields on a page or across the report."
    )]
    async fn audit_report_accessibility(
        &self,
        Parameters(p): Parameters<AuditReportParams>,
    ) -> Json<Value> {
        archive_result(
            layout_doc(&self.pbix, &p.session_id)
                .and_then(|doc| audit_report_accessibility(&doc, p.page.as_deref())),
        )
    }

    #[tool(
        description = "Audit page layout geometry, duplicate visuals, canvas/background consistency, and active theme."
    )]
    async fn audit_report_design(
        &self,
        Parameters(p): Parameters<AuditReportParams>,
    ) -> Json<Value> {
        archive_result(
            layout_doc(&self.pbix, &p.session_id)
                .and_then(|doc| audit_report_design(&doc, p.page.as_deref())),
        )
    }

    #[tool(
        description = "Export selected pages, canvas settings and complete visual-container templates as file-tools.report-template.v1 JSON."
    )]
    async fn export_report_template(
        &self,
        Parameters(p): Parameters<ExportReportTemplateParams>,
    ) -> Json<Value> {
        archive_result(
            layout_doc(&self.pbix, &p.session_id)
                .and_then(|doc| export_report_template(&doc, &p.name, p.pages.as_deref())),
        )
    }

    #[tool(
        description = "Generate pages from a file-tools.report-template.v1 export, using an existing page as a structural seed. Preview unless dry_run=false."
    )]
    async fn generate_report_from_template(
        &self,
        Parameters(p): Parameters<GenerateReportFromTemplateParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            generate_report_from_template(doc, &p.source_page, &p.template)
        }))
    }
}
