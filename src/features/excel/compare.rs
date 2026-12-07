use std::collections::HashSet;

use polars::prelude::DataFrame;
use serde_json::{json, Value};

use crate::features::csv::engine::transformations::any_to_json;

use super::manager::WorkbookManager;

const MAX_COMPARE_CELLS: usize = 10_000_000;

impl WorkbookManager {
    pub async fn compare(
        &self,
        left_id: &str,
        right_id: &str,
        max_cells: usize,
    ) -> Result<Value, String> {
        if max_cells == 0 {
            return Err("invalid_max_cells: must be at least 1".into());
        }
        let left_handle = self.handle(left_id).await?;
        if left_id == right_id {
            let record = left_handle.read().await;
            return compare_sheets(&record.sheets, &record.sheets, left_id, right_id, max_cells);
        }
        let right_handle = self.handle(right_id).await?;
        let left = left_handle.read().await;
        let right = right_handle.read().await;
        compare_sheets(&left.sheets, &right.sheets, left_id, right_id, max_cells)
    }
}

fn compare_sheets(
    left: &[super::types::WorkbookSheet],
    right: &[super::types::WorkbookSheet],
    left_id: &str,
    right_id: &str,
    max_cells: usize,
) -> Result<Value, String> {
    let left_names: HashSet<_> = left.iter().map(|sheet| sheet.name.as_str()).collect();
    let right_names: HashSet<_> = right.iter().map(|sheet| sheet.name.as_str()).collect();
    let mut added_sheets = right_names
        .difference(&left_names)
        .map(|name| (*name).to_string())
        .collect::<Vec<_>>();
    let mut removed_sheets = left_names
        .difference(&right_names)
        .map(|name| (*name).to_string())
        .collect::<Vec<_>>();
    added_sheets.sort();
    removed_sheets.sort();
    let sheet_order_changed = left
        .iter()
        .map(|sheet| sheet.name.as_str())
        .collect::<Vec<_>>()
        != right
            .iter()
            .map(|sheet| sheet.name.as_str())
            .collect::<Vec<_>>();
    let mut compared_cells = 0usize;
    let mut changed_cells = 0usize;
    let mut truncated = false;
    let mut sheet_diffs = Vec::new();
    let mut examples = Vec::new();
    for left_sheet in left {
        let Some(right_sheet) = right.iter().find(|sheet| sheet.name == left_sheet.name) else {
            continue;
        };
        let (max_rows, max_columns) = (
            left_sheet.frame.height().max(right_sheet.frame.height()) + 1,
            left_sheet.frame.width().max(right_sheet.frame.width()),
        );
        let before = changed_cells;
        'cells: for row in 0..max_rows {
            for column in 0..max_columns {
                if compared_cells >= max_cells.min(MAX_COMPARE_CELLS) {
                    truncated = true;
                    break 'cells;
                }
                compared_cells += 1;
                let left_value = cell_value(&left_sheet.frame, row, column);
                let right_value = cell_value(&right_sheet.frame, row, column);
                if left_value != right_value {
                    changed_cells += 1;
                    if examples.len() < 100 {
                        examples.push(json!({
                            "sheet": left_sheet.name,
                            "row": row + 1,
                            "column": column + 1,
                            "left": left_value,
                            "right": right_value,
                        }));
                    }
                }
            }
            if truncated {
                break;
            }
        }
        sheet_diffs.push(json!({
            "sheet": left_sheet.name,
            "left_rows": left_sheet.frame.height(),
            "right_rows": right_sheet.frame.height(),
            "left_columns": left_sheet.frame.width(),
            "right_columns": right_sheet.frame.width(),
            "changed_cells": changed_cells - before,
        }));
        if truncated {
            break;
        }
    }
    Ok(json!({
        "left_workbook_id": left_id,
        "right_workbook_id": right_id,
        "added_sheets": added_sheets,
        "removed_sheets": removed_sheets,
        "sheet_order_changed": sheet_order_changed,
        "sheets": sheet_diffs,
        "cells_compared": compared_cells,
        "changed_cells": changed_cells,
        "examples": examples,
        "truncated": truncated,
    }))
}

fn cell_value(frame: &DataFrame, row: usize, column: usize) -> Value {
    if row == 0 {
        return frame
            .columns()
            .get(column)
            .map(|series| Value::String(series.name().to_string()))
            .unwrap_or(Value::Null);
    }
    frame
        .columns()
        .get(column)
        .and_then(|series| series.get(row - 1).ok())
        .map(any_to_json)
        .unwrap_or(Value::Null)
}
