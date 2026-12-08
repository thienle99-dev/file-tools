//! Power BI report layout tool group.
//!
//! These tools operate on the `Report/Layout` component of a loaded PBIX
//! session. Reads are always safe; mutations default to `dry_run=true` and only
//! touch the in-memory package when the caller opts in with `dry_run=false`.

use super::*;
use crate::features::pbix::PbixManager;
use crate::features::report::*;
use serde_json::{json, Value};

/// Match the PBIX component read guard; report layouts grow with the report.
const MAX_LAYOUT_BYTES: u64 = 16 * 1024 * 1024;
pub(super) const MAX_THEME_BYTES: u64 = 1024 * 1024;
const MAX_THEMES: usize = 200;

fn layout_bytes(pbix: &PbixManager, session_id: &str) -> Result<Vec<u8>, String> {
    pbix.read_component_bytes(session_id, LAYOUT_COMPONENT, MAX_LAYOUT_BYTES)
        .map_err(|error| {
            let pbir = error.starts_with("component_not_found")
                && pbix
                    .components(session_id)
                    .map(|components| {
                        components
                            .iter()
                            .any(|name| name == "Report/definition/report.json")
                    })
                    .unwrap_or(false);
            if pbir {
                "unsupported_report_format: this PBIX uses the PBIR report format (Report/definition) and has no legacy Report/Layout component".into()
            } else {
                error
            }
        })
}

pub(super) fn layout_doc(pbix: &PbixManager, session_id: &str) -> Result<Value, String> {
    parse_layout(&layout_bytes(pbix, session_id)?)
}

/// Read, apply, and optionally persist a layout mutation. The dry-run path
/// evaluates the mutation on a private copy so validation errors are identical.
fn mutate_report<T: Serialize>(
    pbix: &PbixManager,
    session_id: &str,
    dry_run: Option<bool>,
    mutate: impl FnOnce(&mut Value) -> Result<T, String>,
) -> Result<Value, String> {
    if dry_run.unwrap_or(true) {
        let mut doc = layout_doc(pbix, session_id)?;
        let result = mutate(&mut doc)?;
        return Ok(json!({"dry_run": true, "applied": false, "result": result}));
    }
    pbix.update_component(session_id, LAYOUT_COMPONENT, MAX_LAYOUT_BYTES, |bytes| {
        let mut doc = parse_layout(bytes)?;
        let result = mutate(&mut doc)?;
        let bytes = serialize_layout(&doc)?;
        Ok((
            bytes,
            json!({"dry_run": false, "applied": true, "result": result}),
        ))
    })
}

pub(super) fn available_themes(pbix: &PbixManager, session_id: &str) -> Result<Vec<Value>, String> {
    let mut themes = Vec::new();
    for name in pbix.components(session_id)? {
        if themes.len() >= MAX_THEMES {
            break;
        }
        let lower = name.to_ascii_lowercase();
        if !lower.ends_with(".json") || !lower.contains("staticresources") {
            continue;
        }
        let Ok(bytes) = pbix.read_component_bytes(session_id, &name, MAX_THEME_BYTES) else {
            continue;
        };
        let parsed = serde_json::from_slice::<Value>(&bytes).ok();
        let path_hint = lower.contains("themes/");
        let looks_like_theme = parsed.as_ref().is_some_and(|value| {
            [
                "dataColors",
                "visualStyles",
                "textClasses",
                "background",
                "foreground",
                "tableAccent",
            ]
            .iter()
            .any(|key| value.get(*key).is_some())
        });
        if !path_hint && !looks_like_theme {
            continue;
        }
        let theme_name = parsed
            .as_ref()
            .and_then(|value| value.get("name"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| {
                name.rsplit('/')
                    .next()
                    .and_then(|file| file.strip_suffix(".json"))
                    .map(str::to_string)
            });
        let Some(theme_name) = theme_name else {
            continue;
        };
        let kind = if lower.contains("builtinthemes/") {
            "builtin"
        } else if lower.contains("basethemes/") {
            "base"
        } else {
            "custom"
        };
        themes.push(json!({"name": theme_name, "path": name, "kind": kind}));
    }
    themes.sort_by(|a, b| {
        a["name"]
            .as_str()
            .unwrap_or("")
            .cmp(b["name"].as_str().unwrap_or(""))
    });
    themes.dedup_by(|a, b| a["name"] == b["name"]);
    Ok(themes)
}

#[tool_router(router = tool_router_report, vis = "pub(crate)")]
impl CsvServer {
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

    #[tool(
        description = "Summarize report dependencies: page and visual counts, field usage across visuals and the bookmarks that reference them."
    )]
    async fn get_report_dependencies(
        &self,
        Parameters(p): Parameters<ReportSessionParams>,
    ) -> Json<Value> {
        archive_result(layout_doc(&self.pbix, &p.session_id).and_then(|doc| dependencies(&doc)))
    }

    #[tool(
        description = "Find visuals that reference an exact field name across the report or one page."
    )]
    async fn find_field_references(
        &self,
        Parameters(p): Parameters<FindFieldReferencesParams>,
    ) -> Json<Value> {
        archive_result(
            layout_doc(&self.pbix, &p.session_id)
                .and_then(|doc| find_field_references(&doc, &p.field, p.page.as_deref())),
        )
    }

    #[tool(
        description = "Replace a field reference in visual projections and semantic queries, optionally limited to one page. Previews unless dry_run=false."
    )]
    async fn replace_field_references(
        &self,
        Parameters(p): Parameters<ReplaceFieldReferencesParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            replace_field_references(doc, &p.from_field, &p.to_field, p.page.as_deref())
        }))
    }

    #[tool(
        description = "Replace measure references in visual projections and semantic queries, optionally limited to one page. Previews unless dry_run=false."
    )]
    async fn replace_measure_references(
        &self,
        Parameters(p): Parameters<ReplaceMeasureReferencesParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            replace_measure_references(doc, &p.from_measure, &p.to_measure, p.page.as_deref())
        }))
    }

    #[tool(
        description = "Rename multiple visuals with page-scoped collision checks. Previews unless dry_run=false."
    )]
    async fn rename_visuals_batch(
        &self,
        Parameters(p): Parameters<RenameVisualsBatchParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            rename_visuals_batch(doc, &p.renames)
        }))
    }

    #[tool(
        description = "Find visuals with identical type, query, projections and visual filters. Position and formatting are ignored."
    )]
    async fn find_duplicate_visuals(
        &self,
        Parameters(p): Parameters<FindDuplicateVisualsParams>,
    ) -> Json<Value> {
        archive_result(
            layout_doc(&self.pbix, &p.session_id)
                .and_then(|doc| find_duplicate_visuals(&doc, p.page.as_deref())),
        )
    }

    #[tool(
        description = "Find field references absent from a supplied model schema: {tables:[{name,columns:[...],measures:[...]}]} or a tables object keyed by table name."
    )]
    async fn find_broken_references(
        &self,
        Parameters(p): Parameters<FindBrokenReferencesParams>,
    ) -> Json<Value> {
        archive_result(
            layout_doc(&self.pbix, &p.session_id)
                .and_then(|doc| find_broken_references(&doc, &p.model_schema)),
        )
    }

    #[tool(
        description = "List StaticResources package entries whose path or filename is not referenced by Report/Layout; results are candidates only."
    )]
    async fn find_orphan_resources(
        &self,
        Parameters(p): Parameters<FindOrphanResourcesParams>,
    ) -> Json<Value> {
        archive_result((|| {
            let doc = layout_doc(&self.pbix, &p.session_id)?;
            let resources = self.pbix.components(&p.session_id)?;
            find_orphan_resources(&doc, &resources)
        })())
    }

    #[tool(
        description = "Analyze the fields, filters and visual interaction overrides used by one visual."
    )]
    async fn get_visual_dependencies(
        &self,
        Parameters(p): Parameters<VisualDependenciesParams>,
    ) -> Json<Value> {
        archive_result(
            layout_doc(&self.pbix, &p.session_id)
                .and_then(|doc| get_visual_dependencies(&doc, &p.page, &p.visual)),
        )
    }

    #[tool(
        description = "Analyze visuals, unique fields, page filters and bookmarks associated with one page."
    )]
    async fn get_page_dependencies(
        &self,
        Parameters(p): Parameters<PageDependenciesParams>,
    ) -> Json<Value> {
        archive_result(
            layout_doc(&self.pbix, &p.session_id)
                .and_then(|doc| get_page_dependencies(&doc, &p.page)),
        )
    }

    #[tool(
        description = "Apply ordered field replacements, measure replacements and visual renames as one atomic Report/Layout update. Any invalid operation rolls back the entire batch. Previews unless dry_run=false."
    )]
    async fn batch_report_operations(
        &self,
        Parameters(p): Parameters<BatchReportOperationsParams>,
    ) -> Json<Value> {
        archive_result(mutate_report(&self.pbix, &p.session_id, p.dry_run, |doc| {
            batch_report_operations(doc, &p.operations)
        }))
    }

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
