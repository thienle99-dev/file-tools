//! Report visual formatting tool group.

use super::common::*;
use super::*;
use crate::features::report::*;
use serde_json::Value;

#[tool_router(router = tool_router_report_format, vis = "pub(crate)")]
impl FileToolsServer {
    #[tool(
        description = "Read the formatting buckets (objects, vcObjects and visualStyles) for a visual."
    )]
    async fn get_visual_format(
        &self,
        Parameters(p): Parameters<ReportVisualParams>,
    ) -> Json<Value> {
        archive_result(layout_doc(&self.pbix, &p.session_id).and_then(|doc| {
            crate::features::report::get_visual_format(&doc, p.page.as_deref(), &p.visual)
        }))
    }

    #[tool(
        description = "Deep-merge compatible legacy formatting properties into a visual. Previews unless dry_run=false."
    )]
    async fn set_visual_format(
        &self,
        Parameters(p): Parameters<SetVisualFormatParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            crate::features::report::set_visual_format(doc, p.page.as_deref(), &p.visual, &p.format)
        }))
    }

    #[tool(
        description = "Copy formatting between visuals of the same visual type. Previews unless dry_run=false."
    )]
    async fn copy_visual_format(
        &self,
        Parameters(p): Parameters<CopyVisualFormatParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            crate::features::report::copy_visual_format(
                doc,
                p.source_page.as_deref(),
                &p.source_visual,
                p.target_page.as_deref(),
                &p.target_visual,
            )
        }))
    }

    #[tool(
        description = "Remove formatting buckets so the visual falls back to default formatting. Previews unless dry_run=false."
    )]
    async fn reset_visual_format(
        &self,
        Parameters(p): Parameters<VisualFormatTargetParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            crate::features::report::reset_visual_format(doc, p.page.as_deref(), &p.visual)
        }))
    }

    #[tool(
        description = "Deep-merge compatible color settings into singleVisual.objects.dataPoint."
    )]
    async fn set_visual_colors(
        &self,
        Parameters(p): Parameters<VisualFormatBucketParams>,
    ) -> Json<Value> {
        self.set_format_bucket(p, "/singleVisual/objects/dataPoint")
            .await
    }

    #[tool(
        description = "Deep-merge compatible background settings into singleVisual.vcObjects.background."
    )]
    async fn set_visual_background(
        &self,
        Parameters(p): Parameters<VisualFormatBucketParams>,
    ) -> Json<Value> {
        self.set_format_bucket(p, "/singleVisual/vcObjects/background")
            .await
    }

    #[tool(
        description = "Deep-merge compatible border settings into singleVisual.vcObjects.border."
    )]
    async fn set_visual_border(
        &self,
        Parameters(p): Parameters<VisualFormatBucketParams>,
    ) -> Json<Value> {
        self.set_format_bucket(p, "/singleVisual/vcObjects/border")
            .await
    }

    #[tool(
        description = "Deep-merge compatible data label settings into singleVisual.objects.labels."
    )]
    async fn set_visual_labels(
        &self,
        Parameters(p): Parameters<VisualFormatBucketParams>,
    ) -> Json<Value> {
        self.set_format_bucket(p, "/singleVisual/objects/labels")
            .await
    }

    #[tool(
        description = "Set categoryAxis (X) and valueAxis (Y) settings in singleVisual.objects."
    )]
    async fn set_visual_axes(&self, Parameters(p): Parameters<SetVisualAxesParams>) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            crate::features::report::set_visual_axes(
                doc,
                p.page.as_deref(),
                &p.visual,
                p.x_axis.as_ref(),
                p.y_axis.as_ref(),
            )
        }))
    }

    #[tool(description = "Deep-merge compatible legend settings into singleVisual.objects.legend.")]
    async fn set_visual_legend(
        &self,
        Parameters(p): Parameters<VisualFormatBucketParams>,
    ) -> Json<Value> {
        self.set_format_bucket(p, "/singleVisual/objects/legend")
            .await
    }

    #[tool(
        description = "Deep-merge compatible tooltip settings into singleVisual.objects.tooltips."
    )]
    async fn set_visual_tooltip(
        &self,
        Parameters(p): Parameters<VisualFormatBucketParams>,
    ) -> Json<Value> {
        self.set_format_bucket(p, "/singleVisual/objects/tooltips")
            .await
    }

    #[tool(
        description = "Apply one compatible formatting object to multiple visuals. Previews unless dry_run=false."
    )]
    async fn batch_format_visuals(
        &self,
        Parameters(p): Parameters<BatchFormatVisualsParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            crate::features::report::batch_format_visuals(
                doc,
                p.page.as_deref(),
                &p.visuals,
                &p.format,
            )
        }))
    }

    async fn set_format_bucket(
        &self,
        p: VisualFormatBucketParams,
        path: &'static str,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            crate::features::report::set_visual_format_bucket(
                doc,
                p.page.as_deref(),
                &p.visual,
                path,
                &p.properties,
            )
        }))
    }
}
