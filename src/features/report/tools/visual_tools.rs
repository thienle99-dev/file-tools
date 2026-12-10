//! Report visual tool group.

use super::common::*;
use super::*;
use crate::features::report::*;
use serde_json::Value;

#[tool_router(router = tool_router_report_visuals, vis = "pub(crate)")]
impl FileToolsServer {
    #[tool(
        description = "List visuals across a loaded PBIX report, or only one page when page is provided. Includes type, title, position and field roles."
    )]
    async fn list_report_visuals(
        &self,
        Parameters(p): Parameters<ListReportVisualsParams>,
    ) -> Json<Value> {
        archive_result(
            layout_doc(&self.pbix, &p.session_id)
                .and_then(|doc| list_visuals(&doc, p.page.as_deref())),
        )
    }

    #[tool(
        description = "Return full details for one visual: config, query, filters, projections and title. Accepts a visual name or page-scoped index."
    )]
    async fn get_visual_info(&self, Parameters(p): Parameters<ReportVisualParams>) -> Json<Value> {
        archive_result(
            layout_doc(&self.pbix, &p.session_id)
                .and_then(|doc| get_visual(&doc, p.page.as_deref(), &p.visual)),
        )
    }

    #[tool(
        description = "Return the fields a visual uses, grouped into projections, query selects and query filters with entity/property/aggregation details."
    )]
    async fn get_visual_fields(
        &self,
        Parameters(p): Parameters<ReportVisualParams>,
    ) -> Json<Value> {
        archive_result(
            layout_doc(&self.pbix, &p.session_id)
                .and_then(|doc| visual_fields(&doc, p.page.as_deref(), &p.visual)),
        )
    }

    #[tool(
        description = "Return a visual's container position and its config layout position (x, y, width, height, z)."
    )]
    async fn get_visual_position(
        &self,
        Parameters(p): Parameters<ReportVisualParams>,
    ) -> Json<Value> {
        archive_result(
            layout_doc(&self.pbix, &p.session_id)
                .and_then(|doc| get_position(&doc, p.page.as_deref(), &p.visual)),
        )
    }

    #[tool(
        description = "Create a visual from a complete compatible legacy visual-container template on a report page. Previews unless dry_run=false."
    )]
    async fn create_visual(&self, Parameters(p): Parameters<CreateVisualParams>) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            create_visual(doc, &p.page, &p.template, p.name.as_deref(), p.x, p.y)
        }))
    }

    #[tool(description = "Delete one visual from a report page. Previews unless dry_run=false.")]
    async fn delete_visual(&self, Parameters(p): Parameters<DeleteVisualParams>) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            delete_visual(doc, p.page.as_deref(), &p.visual)
        }))
    }

    #[tool(
        description = "Duplicate a visual on its current page with a new name and positional offset. Previews unless dry_run=false."
    )]
    async fn duplicate_visual(
        &self,
        Parameters(p): Parameters<DuplicateVisualParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            duplicate_visual(
                doc,
                p.page.as_deref(),
                &p.visual,
                p.new_name.as_deref(),
                p.offset_x.unwrap_or(20.0),
                p.offset_y.unwrap_or(20.0),
            )
        }))
    }

    #[tool(
        description = "Copy a visual to a target page, preserving its fields, filters and formatting while giving it a unique name. Previews unless dry_run=false."
    )]
    async fn copy_visual_to_page(
        &self,
        Parameters(p): Parameters<CopyVisualToPageParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            copy_visual_to_page(
                doc,
                p.source_page.as_deref(),
                &p.visual,
                &p.target_page,
                p.new_name.as_deref(),
                p.offset_x.unwrap_or(20.0),
                p.offset_y.unwrap_or(20.0),
            )
        }))
    }

    #[tool(
        description = "Change a visual's visualType while preserving its current query and formatting. Previews unless dry_run=false."
    )]
    async fn change_visual_type(
        &self,
        Parameters(p): Parameters<ChangeVisualTypeParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            change_visual_type(doc, p.page.as_deref(), &p.visual, &p.visual_type)
        }))
    }

    #[tool(
        description = "Replace a visual's complete projections and semantic query. Provide a compatible query and projections pair. Previews unless dry_run=false."
    )]
    async fn set_visual_fields(
        &self,
        Parameters(p): Parameters<SetVisualFieldsParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            set_visual_fields(doc, p.page.as_deref(), &p.visual, &p.projections, &p.query)
        }))
    }

    #[tool(
        description = "Replace a visual's semantic Query.OrderBy array. Previews unless dry_run=false."
    )]
    async fn set_visual_sort(&self, Parameters(p): Parameters<SetVisualSortParams>) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            set_visual_sort(doc, p.page.as_deref(), &p.visual, &p.order_by)
        }))
    }

    #[tool(
        description = "Set visual visibility using the legacy visual container's isHidden flag. Previews unless dry_run=false."
    )]
    async fn set_visual_visibility(
        &self,
        Parameters(p): Parameters<SetVisualVisibilityParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            set_visual_visibility(doc, p.page.as_deref(), &p.visual, p.visible)
        }))
    }

    #[tool(
        description = "Set a visual's z-order in both the container and config layout positions. Previews unless dry_run=false."
    )]
    async fn set_visual_z_order(
        &self,
        Parameters(p): Parameters<SetVisualZOrderParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            set_visual_z_order(doc, p.page.as_deref(), &p.visual, p.z)
        }))
    }

    #[tool(
        description = "Group selected visuals when their existing layout schema exposes groupId. Returns unsupported_visual_grouping without mutation otherwise."
    )]
    async fn group_visuals(&self, Parameters(p): Parameters<GroupVisualsParams>) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            group_visuals(doc, &p.page, &p.visuals, p.group_id.as_deref())
        }))
    }

    #[tool(
        description = "Remove groupId from selected visuals when their existing layout schema exposes it. Previews unless dry_run=false."
    )]
    async fn ungroup_visuals(
        &self,
        Parameters(p): Parameters<UngroupVisualsParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            ungroup_visuals(doc, &p.page, &p.visuals)
        }))
    }

    #[tool(
        description = "Lock or unlock selected visuals only when an existing boolean lock field is present in the layout schema. Previews unless dry_run=false."
    )]
    async fn lock_visuals(&self, Parameters(p): Parameters<LockVisualsParams>) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            lock_visuals(doc, &p.page, &p.visuals, p.locked)
        }))
    }

    #[tool(
        description = "Move a visual on its page, updating the container and matching config layout position. Previews unless dry_run=false."
    )]
    async fn set_visual_position(
        &self,
        Parameters(p): Parameters<SetVisualPositionParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            set_position(doc, p.page.as_deref(), &p.visual, p.x, p.y)
        }))
    }

    #[tool(
        description = "Resize a visual, updating the container and matching config layout position. Width and height must be positive. Previews unless dry_run=false."
    )]
    async fn resize_visual(&self, Parameters(p): Parameters<ResizeVisualParams>) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            resize(doc, p.page.as_deref(), &p.visual, p.width, p.height)
        }))
    }

    #[tool(
        description = "Set a visual title literal and visibility. Existing title styling is preserved. Previews unless dry_run=false."
    )]
    async fn update_visual_title(
        &self,
        Parameters(p): Parameters<UpdateVisualTitleParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            update_title(doc, p.page.as_deref(), &p.visual, &p.title, p.show)
        }))
    }

    #[tool(
        description = "Deep-merge an object into a visual's config, defaulting to /singleVisual and restricted to that subtree. Previews unless dry_run=false."
    )]
    async fn update_visual_properties(
        &self,
        Parameters(p): Parameters<UpdateVisualPropertiesParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            update_properties(
                doc,
                p.page.as_deref(),
                &p.visual,
                &p.properties,
                p.path.as_deref(),
            )
        }))
    }
}
