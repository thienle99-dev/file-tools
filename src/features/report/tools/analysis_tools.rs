//! Report dependency and reference analysis tool group.

use super::common::*;
use super::*;
use crate::features::report::*;
use serde_json::Value;

#[tool_router(router = tool_router_report_analysis, vis = "pub(crate)")]
impl FileToolsServer {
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
}
