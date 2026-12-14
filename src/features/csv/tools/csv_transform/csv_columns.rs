//! csv_transform columns tool group.

use super::*;
use crate::features::csv::engine::transformations as tf;

#[tool_router(router = tool_router_csv_columns, vis = "pub(crate)")]
impl FileToolsServer {
    /// Selects columns.
    #[tool(description = "Select specific columns from the dataframe.")]
    async fn select_columns(
        &self,
        Parameters(p): Parameters<ColumnsParams>,
    ) -> Json<serde_json::Value> {
        let cols = p.columns.clone();
        let log = crate::features::csv::history::operation::record(
            "select",
            serde_json::json!({"columns": cols}),
        );
        match self
            .csv
            .service
            .commit_with_log(&p.session_id, "select", log, move |df| {
                tf::select_columns(df, &cols)
            })
            .await
        {
            Ok(r) => Json(serde_json::json!(MutationResult {
                success: true,
                session_id: p.session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                save: save_info(r.save),
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Renames columns.
    #[tool(description = "Rename columns in the dataframe.")]
    async fn rename_columns(
        &self,
        Parameters(p): Parameters<RenameColumnsParams>,
    ) -> Json<serde_json::Value> {
        let mapping = p.mapping.clone();
        let log = crate::features::csv::history::operation::record(
            "rename",
            serde_json::json!({"mapping": mapping}),
        );
        match self
            .csv
            .service
            .commit_with_log(&p.session_id, "rename", log, move |df| {
                tf::rename_columns(df, &mapping)
            })
            .await
        {
            Ok(r) => Json(serde_json::json!(MutationResult {
                success: true,
                session_id: p.session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                save: save_info(r.save),
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Removes columns.
    #[tool(description = "Remove columns from the dataframe.")]
    async fn remove_columns(
        &self,
        Parameters(p): Parameters<ColumnsParams>,
    ) -> Json<serde_json::Value> {
        let cols = p.columns.clone();
        let log = crate::features::csv::history::operation::record(
            "remove_column",
            serde_json::json!({"columns": cols}),
        );
        match self
            .csv
            .service
            .commit_with_log(&p.session_id, "remove_column", log, move |df| {
                tf::remove_columns(df, &cols)
            })
            .await
        {
            Ok(r) => Json(serde_json::json!(MutationResult {
                success: true,
                session_id: p.session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                save: save_info(r.save),
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Adds a constant column or one from a formula.
    #[tool(description = "Add a new column to the dataframe.")]
    async fn add_column(
        &self,
        Parameters(p): Parameters<AddColumnParams>,
    ) -> Json<serde_json::Value> {
        // A formula is parsed against the closed grammar and compiled to a Polars
        // expression before the mutation runs.
        if let Some(formula) = &p.formula {
            let frame = match self.csv.service.frame(&p.session_id).await {
                Ok(f) => f,
                Err(e) => return Json(err(e)),
            };
            let columns: Vec<String> = frame
                .get_column_names()
                .iter()
                .map(|c| c.to_string())
                .collect();
            let expr =
                match crate::features::csv::engine::expressions::compile_formula(formula, &columns)
                {
                    Ok(e) => e,
                    Err(e) => {
                        return Json(serde_json::json!(ErrorResult {
                            success: false,
                            error: e.to_string(),
                            code: crate::error::codes::UNSUPPORTED_EXPRESSION.to_string(),
                        }));
                    }
                };
            let name = p.name.clone();
            let log = crate::features::csv::history::operation::record(
                "add_column",
                serde_json::json!({"column": name, "formula": formula}),
            );
            return match self
                .csv
                .service
                .commit_with_log(&p.session_id, "add_column", log, move |df| {
                    tf::add_formula_column(df, &name, expr)
                })
                .await
            {
                Ok(r) => Json(serde_json::json!(MutationResult {
                    success: true,
                    session_id: p.session_id,
                    revision_id: r.revision_id,
                    rows: r.rows,
                    columns: r.columns,
                    save: save_info(r.save),
                })),
                Err(e) => Json(err(e)),
            };
        }

        let name = p.name.clone();
        let value = p.value.clone().unwrap_or(serde_json::Value::Null);
        let log = crate::features::csv::history::operation::record(
            "add_column",
            serde_json::json!({"column": name, "value": value}),
        );
        match self
            .csv
            .service
            .commit_with_log(&p.session_id, "add_column", log, move |df| {
                tf::add_constant_column(df, &name, &value)
            })
            .await
        {
            Ok(r) => Json(serde_json::json!(MutationResult {
                success: true,
                session_id: p.session_id,
                revision_id: r.revision_id,
                rows: r.rows,
                columns: r.columns,
                save: save_info(r.save),
            })),
            Err(e) => Json(err(e)),
        }
    }

    /// Change a column's data type.
    #[tool(description = "Change the data type of a column.")]
    async fn change_column_type(
        &self,
        Parameters(p): Parameters<ChangeColumnTypeParams>,
    ) -> Json<serde_json::Value> {
        let column = p.column.clone();
        let dtype = p.dtype.clone();
        let errors = p.errors.clone();
        let log = crate::features::csv::history::operation::record(
            "change_type",
            serde_json::json!({"column": column, "dtype": dtype, "errors": errors}),
        );
        let info = Arc::new(std::sync::Mutex::new(None));
        let info_c = info.clone();
        match self
            .csv
            .service
            .commit_with_log(&p.session_id, "change_type", log, move |df| {
                let (out, change) = tf::change_column_type(df, &column, &dtype, &errors)?;
                *info_c.lock().unwrap() = Some(change);
                Ok(out)
            })
            .await
        {
            Ok(r) => {
                let change = info
                    .lock()
                    .unwrap()
                    .take()
                    .expect("change info set on success");
                Json(serde_json::json!({
                    "success": true,
                    "session_id": p.session_id,
                    "revision_id": r.revision_id,
                    "column": p.column,
                    "original_type": change.original_type,
                    "new_type": change.new_type,
                    "null_count_before": change.null_count_before,
                    "null_count_after": change.null_count_after,
                    "conversion_errors": change.conversion_errors,
                    "save": save_info(r.save),
                }))
            }
            Err(e) => Json(err(e)),
        }
    }

    /// Update values in a column.
    #[tool(description = "Update values in a specific column.")]
    async fn update_column(
        &self,
        Parameters(p): Parameters<UpdateColumnParams>,
    ) -> Json<serde_json::Value> {
        let column = p.column.clone();
        let operation = p.operation.clone();
        let value = p.value.clone();
        let pattern = p.pattern.clone();
        let replacement = p.replacement.clone();
        let log = crate::features::csv::history::operation::record(
            "update_column",
            serde_json::json!({"column": column, "operation": operation, "value": value, "pattern": pattern, "replacement": replacement}),
        );
        let info = Arc::new(std::sync::Mutex::new(None));
        let info_c = info.clone();
        match self
            .csv
            .service
            .commit_with_log(&p.session_id, "update_column", log, move |df| {
                let (out, update) = tf::update_column(
                    df,
                    &column,
                    &operation,
                    value.as_ref(),
                    pattern.as_deref(),
                    replacement.as_deref(),
                )?;
                *info_c.lock().unwrap() = Some(update);
                Ok(out)
            })
            .await
        {
            Ok(r) => {
                let update = info
                    .lock()
                    .unwrap()
                    .take()
                    .expect("update info set on success");
                Json(serde_json::json!({
                    "success": true,
                    "session_id": p.session_id,
                    "revision_id": r.revision_id,
                    "column": p.column,
                    "operation": p.operation,
                    "original_sample": update.original_sample,
                    "updated_sample": update.updated_sample,
                    "rows_updated": update.rows_updated,
                    "save": save_info(r.save),
                }))
            }
            Err(e) => Json(err(e)),
        }
    }
}
