//! Cell and range operations over workbook sheets.

use polars::prelude::{DataFrame, NamedFrom, Series};
use serde_json::{Value, json};

use crate::features::csv::engine::transformations::any_to_json;

use super::manager::WorkbookManager;
use super::types::{CellRange, WorkbookSheet};

const MAX_RANGE_CELLS: usize = 100_000;

impl WorkbookManager {
    pub async fn edit_excel_rows(
        &self,
        id: &str,
        sheet_name: &str,
        start: usize,
        count: usize,
        insert: bool,
    ) -> Result<Value, String> {
        shift_axis(self, id, sheet_name, start, count, insert, true).await
    }

    pub async fn edit_excel_columns(
        &self,
        id: &str,
        sheet_name: &str,
        start: usize,
        count: usize,
        insert: bool,
    ) -> Result<Value, String> {
        shift_axis(self, id, sheet_name, start, count, insert, false).await
    }

    pub async fn set_row_height(
        &self,
        id: &str,
        sheet_name: &str,
        row: usize,
        height: f64,
    ) -> Result<Value, String> {
        if row == 0 || row > 1_048_576 || !height.is_finite() || !(0.0..=409.0).contains(&height) {
            return Err(
                "invalid_row_height: row must be within Excel limits and height between 0 and 409"
                    .into(),
            );
        }
        let handle = self.handle(id).await?;
        let mut record = handle.write().await;
        let sheet = find_sheet_mut(&mut record.sheets, sheet_name)?;
        sheet.row_heights.insert(row, height);
        Ok(json!({"row":row,"height":height}))
    }

    pub async fn set_column_width(
        &self,
        id: &str,
        sheet_name: &str,
        column: usize,
        width: f64,
    ) -> Result<Value, String> {
        if column == 0 || column > 16_384 || !width.is_finite() || !(0.0..=255.0).contains(&width) {
            return Err("invalid_column_width: column must be within Excel limits and width between 0 and 255".into());
        }
        let handle = self.handle(id).await?;
        let mut record = handle.write().await;
        let sheet = find_sheet_mut(&mut record.sheets, sheet_name)?;
        sheet.column_widths.insert(column, width);
        Ok(json!({"column":column,"width":width}))
    }

    pub async fn set_row_visibility(
        &self,
        id: &str,
        sheet_name: &str,
        row: usize,
        hidden: bool,
    ) -> Result<Value, String> {
        if row == 0 || row > 1_048_576 {
            return Err("invalid_row: outside Excel limits".into());
        }
        let handle = self.handle(id).await?;
        let mut record = handle.write().await;
        let sheet = find_sheet_mut(&mut record.sheets, sheet_name)?;
        set_hidden(&mut sheet.hidden_rows, row, hidden);
        Ok(json!({"row":row,"hidden":hidden}))
    }

    pub async fn set_column_visibility(
        &self,
        id: &str,
        sheet_name: &str,
        column: usize,
        hidden: bool,
    ) -> Result<Value, String> {
        if column == 0 || column > 16_384 {
            return Err("invalid_column: outside Excel limits".into());
        }
        let handle = self.handle(id).await?;
        let mut record = handle.write().await;
        let sheet = find_sheet_mut(&mut record.sheets, sheet_name)?;
        set_hidden(&mut sheet.hidden_columns, column, hidden);
        Ok(json!({"column":column,"hidden":hidden}))
    }

    pub async fn read_cell(&self, id: &str, sheet_name: &str, cell: &str) -> Result<Value, String> {
        let (row, column) = parse_cell(cell)?;
        let handle = self.handle(id).await?;
        let record = handle.read().await;
        let sheet = find_sheet(&record.sheets, sheet_name)?;
        Ok(cell_json(sheet, row, column))
    }

    pub async fn write_cell(
        &self,
        id: &str,
        sheet_name: &str,
        cell: &str,
        value: Value,
        formula: Option<String>,
    ) -> Result<Value, String> {
        let (row, column) = parse_cell(cell)?;
        let handle = self.handle(id).await?;
        let mut record = handle.write().await;
        let sheet = find_sheet_mut(&mut record.sheets, sheet_name)?;
        let mut grid = frame_grid(&sheet.frame);
        grow_grid(&mut grid, row, column);
        grid[row - 1][column - 1] = value;
        sheet.frame = grid_frame(grid)?;
        let key = (row, column);
        if let Some(formula) = formula {
            sheet.cell_metadata.entry(key).or_default().formula = Some(formula);
        } else {
            sheet.cell_metadata.remove(&key);
        }
        Ok(cell_json(sheet, row, column))
    }

    pub async fn read_range(
        &self,
        id: &str,
        sheet_name: &str,
        range: &str,
    ) -> Result<Value, String> {
        let area = parse_range(range)?;
        let handle = self.handle(id).await?;
        let record = handle.read().await;
        let sheet = find_sheet(&record.sheets, sheet_name)?;
        let mut rows = Vec::new();
        for row in area.start_row..=area.end_row {
            rows.push(
                (area.start_column..=area.end_column)
                    .map(|column| cell_json(sheet, row, column))
                    .collect::<Vec<_>>(),
            );
        }
        Ok(
            json!({"range": range, "rows": rows, "row_count": rows.len(), "column_count": area.end_column-area.start_column+1}),
        )
    }

    pub async fn write_range(
        &self,
        id: &str,
        sheet_name: &str,
        start_cell: &str,
        values: Vec<Vec<Value>>,
    ) -> Result<Value, String> {
        let area = parse_range(start_cell)?;
        let start_row = area.start_row;
        let start_column = area.start_column;
        if values
            .iter()
            .any(|row| row.len() != values.first().map_or(0, Vec::len))
        {
            return Err("invalid_matrix: all rows must have the same number of columns".into());
        }
        let width = values.first().map_or(0, Vec::len);
        if values.is_empty() || width == 0 {
            return Err("invalid_matrix: provide at least one row and one column".into());
        }
        if area.end_row - area.start_row + 1 != values.len()
            || area.end_column - area.start_column + 1 != width
        {
            return Err("range_mismatch: matrix dimensions must match the requested range".into());
        }
        check_area(start_row, start_column, values.len(), width)?;
        let handle = self.handle(id).await?;
        let mut record = handle.write().await;
        let sheet = find_sheet_mut(&mut record.sheets, sheet_name)?;
        let mut grid = frame_grid(&sheet.frame);
        for (r, values_row) in values.iter().enumerate() {
            for (c, value) in values_row.iter().enumerate() {
                let row = start_row + r;
                let column = start_column + c;
                grow_grid(&mut grid, row, column);
                grid[row - 1][column - 1] = value.clone();
                sheet.cell_metadata.remove(&(row, column));
            }
        }
        let rows_written = values.len();
        sheet.frame = grid_frame(grid)?;
        Ok(
            json!({"start_cell": start_cell, "rows_written": rows_written, "columns_written": width}),
        )
    }

    pub async fn clear_range(
        &self,
        id: &str,
        sheet_name: &str,
        range: &str,
        clear_values: bool,
        clear_formulas: bool,
        clear_formatting: bool,
    ) -> Result<Value, String> {
        let area = parse_range(range)?;
        if !clear_values && !clear_formulas && !clear_formatting {
            return Err("invalid_clear: choose values, formulas, or formatting".into());
        }
        let handle = self.handle(id).await?;
        let mut record = handle.write().await;
        let sheet = find_sheet_mut(&mut record.sheets, sheet_name)?;
        let mut grid = frame_grid(&sheet.frame);
        for row in area.start_row..=area.end_row {
            for column in area.start_column..=area.end_column {
                if clear_values {
                    grow_grid(&mut grid, row, column);
                    grid[row - 1][column - 1] = Value::Null;
                }
                if let Some(meta) = sheet.cell_metadata.get_mut(&(row, column)) {
                    if clear_formulas {
                        meta.formula = None;
                    }
                    if clear_formatting {
                        meta.format = None;
                    }
                }
                if sheet
                    .cell_metadata
                    .get(&(row, column))
                    .is_some_and(|m| m.formula.is_none() && m.format.is_none())
                {
                    sheet.cell_metadata.remove(&(row, column));
                }
            }
        }
        sheet.frame = grid_frame(grid)?;
        Ok(
            json!({"cleared_range": range, "clear_values": clear_values, "clear_formulas": clear_formulas, "clear_formatting": clear_formatting}),
        )
    }

    pub async fn copy_range(
        &self,
        id: &str,
        sheet_name: &str,
        source: &str,
        destination: &str,
    ) -> Result<Value, String> {
        let src = parse_range(source)?;
        let (dest_row, dest_col) = parse_cell(destination)?;
        check_area(
            dest_row,
            dest_col,
            src.end_row - src.start_row + 1,
            src.end_column - src.start_column + 1,
        )?;
        let handle = self.handle(id).await?;
        let mut record = handle.write().await;
        let sheet = find_sheet_mut(&mut record.sheets, sheet_name)?;
        let snapshot = (src.start_row..=src.end_row)
            .map(|r| {
                (src.start_column..=src.end_column)
                    .map(|c| {
                        (
                            cell_json(sheet, r, c),
                            sheet.cell_metadata.get(&(r, c)).cloned(),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let mut grid = frame_grid(&sheet.frame);
        for (r, row) in snapshot.iter().enumerate() {
            for (c, (cell, metadata)) in row.iter().enumerate() {
                let rr = dest_row + r;
                let cc = dest_col + c;
                grow_grid(&mut grid, rr, cc);
                grid[rr - 1][cc - 1] = cell["value"].clone();
                let key = (rr, cc);
                if let Some(metadata) = metadata {
                    sheet.cell_metadata.insert(key, metadata.clone());
                } else {
                    sheet.cell_metadata.remove(&key);
                }
            }
        }
        sheet.frame = grid_frame(grid)?;
        Ok(json!({"source":source,"destination":destination}))
    }

    pub async fn move_range(
        &self,
        id: &str,
        sheet_name: &str,
        source: &str,
        destination: &str,
    ) -> Result<Value, String> {
        let src = parse_range(source)?;
        let (dest_row, dest_col) = parse_cell(destination)?;
        let height = src.end_row - src.start_row + 1;
        let width = src.end_column - src.start_column + 1;
        check_area(dest_row, dest_col, height, width)?;
        let handle = self.handle(id).await?;
        let mut record = handle.write().await;
        let sheet = find_sheet_mut(&mut record.sheets, sheet_name)?;
        let source_cells = (src.start_row..=src.end_row)
            .map(|row| {
                (src.start_column..=src.end_column)
                    .map(|column| {
                        (
                            cell_json(sheet, row, column),
                            sheet.cell_metadata.get(&(row, column)).cloned(),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let mut grid = frame_grid(&sheet.frame);
        for row in src.start_row..=src.end_row {
            for column in src.start_column..=src.end_column {
                if row <= grid.len() && column <= grid[row - 1].len() {
                    grid[row - 1][column - 1] = Value::Null;
                }
                sheet.cell_metadata.remove(&(row, column));
            }
        }
        for (r, row) in source_cells.iter().enumerate() {
            for (c, (cell, metadata)) in row.iter().enumerate() {
                let rr = dest_row + r;
                let cc = dest_col + c;
                grow_grid(&mut grid, rr, cc);
                grid[rr - 1][cc - 1] = cell["value"].clone();
                if let Some(metadata) = metadata {
                    sheet.cell_metadata.insert((rr, cc), metadata.clone());
                } else {
                    sheet.cell_metadata.remove(&(rr, cc));
                }
            }
        }
        sheet.frame = grid_frame(grid)?;
        Ok(json!({"source":source,"destination":destination}))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn find_cells(
        &self,
        id: &str,
        sheet_name: &str,
        range: Option<&str>,
        query: &str,
        regex: bool,
        case_sensitive: bool,
        search_formulas: bool,
    ) -> Result<Value, String> {
        if query.is_empty() {
            return Err("empty_search: search text must not be empty".into());
        }
        let handle = self.handle(id).await?;
        let record = handle.read().await;
        let sheet = find_sheet(&record.sheets, sheet_name)?;
        let re = if regex {
            Some(
                regex::RegexBuilder::new(query)
                    .case_insensitive(!case_sensitive)
                    .build()
                    .map_err(|e| format!("invalid_regex: {e}"))?,
            )
        } else {
            None
        };
        let mut matches = Vec::new();
        let grid = frame_grid(&sheet.frame);
        let area = range.map(parse_range).transpose()?.unwrap_or(CellRange {
            start_row: 1,
            start_column: 1,
            end_row: grid.len().max(1),
            end_column: grid.iter().map(Vec::len).max().unwrap_or(1),
        });
        for r in area.start_row.saturating_sub(1)..area.end_row.min(grid.len()) {
            for c in area.start_column.saturating_sub(1)..area.end_column {
                let Some(value) = grid.get(r).and_then(|row| row.get(c)) else {
                    continue;
                };
                let text = value
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| value.to_string());
                let formula = sheet
                    .cell_metadata
                    .get(&(r + 1, c + 1))
                    .and_then(|m| m.formula.as_deref());
                let matches_query = |hay: &str| {
                    if let Some(re) = &re {
                        re.is_match(hay)
                    } else if case_sensitive {
                        hay.contains(query)
                    } else {
                        hay.to_lowercase().contains(&query.to_lowercase())
                    }
                };
                let found =
                    matches_query(&text) || (search_formulas && formula.is_some_and(matches_query));
                if found {
                    matches.push(json!({"cell":format!("{}{}",column_name(c+1),r+1),"value":value,"formula":formula}));
                    if matches.len() >= 1000 {
                        break;
                    }
                }
            }
            if matches.len() >= 1000 {
                break;
            }
        }
        Ok(json!({"matches":matches,"truncated":matches.len()>=1000}))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn replace_cells(
        &self,
        id: &str,
        sheet_name: &str,
        range: Option<&str>,
        query: &str,
        replacement: &str,
        regex: bool,
        case_sensitive: bool,
        include_formulas: bool,
    ) -> Result<Value, String> {
        if query.is_empty() {
            return Err("empty_search: search text must not be empty".into());
        }
        let handle = self.handle(id).await?;
        let mut record = handle.write().await;
        let sheet = find_sheet_mut(&mut record.sheets, sheet_name)?;
        let mut grid = frame_grid(&sheet.frame);
        let re = if regex {
            Some(
                regex::RegexBuilder::new(query)
                    .case_insensitive(!case_sensitive)
                    .build()
                    .map_err(|e| format!("invalid_regex: {e}"))?,
            )
        } else {
            None
        };
        let mut count = 0;
        let area = range.map(parse_range).transpose()?.unwrap_or(CellRange {
            start_row: 1,
            start_column: 1,
            end_row: grid.len().max(1),
            end_column: grid.iter().map(Vec::len).max().unwrap_or(1),
        });
        for (r, row) in grid.iter_mut().enumerate() {
            for (c, value) in row.iter_mut().enumerate() {
                if r + 1 < area.start_row
                    || r + 1 > area.end_row
                    || c + 1 < area.start_column
                    || c + 1 > area.end_column
                {
                    continue;
                }
                let key = (r + 1, c + 1);
                if include_formulas {
                    if let Some(formula) = sheet
                        .cell_metadata
                        .get(&key)
                        .and_then(|m| m.formula.as_deref())
                    {
                        let updated = if let Some(re) = &re {
                            re.replace_all(formula, replacement).into_owned()
                        } else if case_sensitive {
                            formula.replace(query, replacement)
                        } else {
                            regex::RegexBuilder::new(&regex::escape(query))
                                .case_insensitive(true)
                                .build()
                                .map_err(|e| format!("invalid_regex: {e}"))?
                                .replace_all(formula, replacement)
                                .into_owned()
                        };
                        if updated != formula {
                            sheet.cell_metadata.entry(key).or_default().formula = Some(updated);
                            count += 1;
                            continue;
                        }
                    }
                }
                let text = value
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| value.to_string());
                let replaced = if let Some(re) = &re {
                    re.replace_all(&text, replacement).into_owned()
                } else if case_sensitive {
                    text.replace(query, replacement)
                } else {
                    regex::RegexBuilder::new(&regex::escape(query))
                        .case_insensitive(true)
                        .build()
                        .map_err(|e| format!("invalid_regex: {e}"))?
                        .replace_all(&text, replacement)
                        .into_owned()
                };
                if replaced != text {
                    *value = Value::String(replaced);
                    sheet.cell_metadata.entry(key).or_default().formula = None;
                    if sheet
                        .cell_metadata
                        .get(&key)
                        .is_some_and(|m| m.format.is_none())
                    {
                        sheet.cell_metadata.remove(&key);
                    }
                    count += 1;
                }
            }
        }
        sheet.frame = grid_frame(grid)?;
        Ok(json!({"replacements":count}))
    }

    pub async fn merge_cells(
        &self,
        id: &str,
        sheet_name: &str,
        range: &str,
    ) -> Result<Value, String> {
        let area = parse_range(range)?;
        if area.start_row == area.end_row && area.start_column == area.end_column {
            return Err("invalid_merge: range must contain at least two cells".into());
        }
        let handle = self.handle(id).await?;
        let mut record = handle.write().await;
        let sheet = find_sheet_mut(&mut record.sheets, sheet_name)?;
        if sheet.merged_ranges.iter().any(|r| ranges_overlap(*r, area)) {
            return Err("overlapping_merge: range overlaps an existing merged range".into());
        }
        sheet.merged_ranges.push(area);
        Ok(json!({"merged_range":range}))
    }
    pub async fn unmerge_cells(
        &self,
        id: &str,
        sheet_name: &str,
        range: &str,
    ) -> Result<Value, String> {
        let area = parse_range(range)?;
        let handle = self.handle(id).await?;
        let mut record = handle.write().await;
        let sheet = find_sheet_mut(&mut record.sheets, sheet_name)?;
        let before = sheet.merged_ranges.len();
        sheet.merged_ranges.retain(|r| *r != area);
        if before == sheet.merged_ranges.len() {
            return Err("merge_not_found: range is not merged".into());
        }
        Ok(json!({"unmerged_range":range}))
    }
    pub async fn get_used_range(&self, id: &str, sheet_name: &str) -> Result<Value, String> {
        let handle = self.handle(id).await?;
        let record = handle.read().await;
        let sheet = find_sheet(&record.sheets, sheet_name)?;
        let grid = frame_grid(&sheet.frame);
        let mut rows = 0;
        let mut cols = 0;
        for (row_index, row) in grid.iter().enumerate() {
            for (column_index, value) in row.iter().enumerate() {
                if !value.is_null() {
                    rows = rows.max(row_index + 1);
                    cols = cols.max(column_index + 1);
                }
            }
        }
        rows = rows
            .max(sheet.cell_metadata.keys().map(|x| x.0).max().unwrap_or(0))
            .max(
                sheet
                    .merged_ranges
                    .iter()
                    .map(|range| range.end_row)
                    .max()
                    .unwrap_or(0),
            );
        cols = cols
            .max(sheet.cell_metadata.keys().map(|x| x.1).max().unwrap_or(0))
            .max(
                sheet
                    .merged_ranges
                    .iter()
                    .map(|range| range.end_column)
                    .max()
                    .unwrap_or(0),
            );
        Ok(
            json!({"used_range":if rows==0||cols==0{Value::Null}else{json!(format!("A1:{}{}",column_name(cols),rows))},"rows":rows,"columns":cols}),
        )
    }
}

async fn shift_axis(
    manager: &WorkbookManager,
    id: &str,
    sheet_name: &str,
    start: usize,
    count: usize,
    insert: bool,
    rows_axis: bool,
) -> Result<Value, String> {
    let limit = if rows_axis { 1_048_576 } else { 16_384 };
    if start == 0 || count == 0 || start > limit || count > limit {
        return Err("invalid_dimension: start and count must be within Excel limits".into());
    }
    let end = start
        .checked_add(count - 1)
        .ok_or("invalid_dimension: overflow")?;
    if end > limit {
        return Err("excel_dimensions_exceeded: operation exceeds worksheet limits".into());
    }
    let handle = manager.handle(id).await?;
    let mut record = handle.write().await;
    let sheet = find_sheet_mut(&mut record.sheets, sheet_name)?;
    let mut grid = frame_grid(&sheet.frame);
    let current = if rows_axis {
        grid.len()
    } else {
        grid.iter().map(Vec::len).max().unwrap_or(0)
    };
    if insert {
        if start > current.saturating_add(1) {
            return Err(
                "invalid_dimension: insertion must be within or adjacent to used range".into(),
            );
        }
        if current.checked_add(count).is_none_or(|next| next > limit) {
            return Err("excel_dimensions_exceeded: operation exceeds worksheet limits".into());
        }
        if rows_axis {
            let width = grid.iter().map(Vec::len).max().unwrap_or(0);
            for _ in 0..count {
                grid.insert(start - 1, vec![Value::Null; width]);
            }
        } else {
            for row in &mut grid {
                for _ in 0..count {
                    row.insert(start - 1, Value::Null);
                }
            }
        }
    } else {
        if start > current || end > current {
            return Err("invalid_dimension: deletion must fall within used range".into());
        }
        if rows_axis {
            grid.drain(start - 1..end);
        } else {
            for row in &mut grid {
                row.drain(start - 1..end);
            }
        }
    }
    sheet.frame = grid_frame(grid)?;
    remap_sheet_metadata(sheet, start, count, insert, rows_axis);
    Ok(
        json!({"workbook_id":id,"sheet_name":sheet_name,"start":start,"count":count,"operation":if insert{"inserted"}else{"deleted"},"dimension":if rows_axis{"rows"}else{"columns"}}),
    )
}

fn remap_sheet_metadata(
    sheet: &mut WorkbookSheet,
    start: usize,
    count: usize,
    insert: bool,
    rows_axis: bool,
) {
    let shift = |index: usize| -> Option<usize> {
        if insert {
            if index >= start {
                index.checked_add(count)
            } else {
                Some(index)
            }
        } else if index >= start && index < start + count {
            None
        } else if index >= start + count {
            Some(index - count)
        } else {
            Some(index)
        }
    };
    let mut metadata = std::collections::BTreeMap::new();
    for ((row, column), value) in std::mem::take(&mut sheet.cell_metadata) {
        let key = if rows_axis {
            shift(row).map(|r| (r, column))
        } else {
            shift(column).map(|c| (row, c))
        };
        if let Some(key) = key {
            metadata.insert(key, value);
        }
    }
    sheet.cell_metadata = metadata;
    let mut ranges = Vec::new();
    for mut range in std::mem::take(&mut sheet.merged_ranges) {
        let (first, last) = if rows_axis {
            (range.start_row, range.end_row)
        } else {
            (range.start_column, range.end_column)
        };
        if !insert && first < start + count && last >= start {
            continue;
        }
        let (Some(new_first), Some(new_last)) = (shift(first), shift(last)) else {
            continue;
        };
        if rows_axis {
            range.start_row = new_first;
            range.end_row = new_last;
        } else {
            range.start_column = new_first;
            range.end_column = new_last;
        }
        ranges.push(range);
    }
    sheet.merged_ranges = ranges;
    if rows_axis {
        sheet.row_heights = remap_index_map(std::mem::take(&mut sheet.row_heights), &shift);
        sheet.hidden_rows = remap_index_set(std::mem::take(&mut sheet.hidden_rows), &shift);
    } else {
        sheet.column_widths = remap_index_map(std::mem::take(&mut sheet.column_widths), &shift);
        sheet.hidden_columns = remap_index_set(std::mem::take(&mut sheet.hidden_columns), &shift);
    }
}

fn remap_index_map<T>(
    source: std::collections::BTreeMap<usize, T>,
    shift: &impl Fn(usize) -> Option<usize>,
) -> std::collections::BTreeMap<usize, T> {
    source
        .into_iter()
        .filter_map(|(index, value)| shift(index).map(|next| (next, value)))
        .collect()
}

fn remap_index_set(
    source: std::collections::HashSet<usize>,
    shift: &impl Fn(usize) -> Option<usize>,
) -> std::collections::HashSet<usize> {
    source.into_iter().filter_map(shift).collect()
}

fn set_hidden(hidden: &mut std::collections::HashSet<usize>, index: usize, value: bool) {
    if value {
        hidden.insert(index);
    } else {
        hidden.remove(&index);
    }
}

fn find_sheet<'a>(sheets: &'a [WorkbookSheet], name: &str) -> Result<&'a WorkbookSheet, String> {
    sheets
        .iter()
        .find(|s| s.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| format!("sheet_not_found: {name}"))
}
fn find_sheet_mut<'a>(
    sheets: &'a mut [WorkbookSheet],
    name: &str,
) -> Result<&'a mut WorkbookSheet, String> {
    sheets
        .iter_mut()
        .find(|s| s.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| format!("sheet_not_found: {name}"))
}
fn cell_json(sheet: &WorkbookSheet, row: usize, column: usize) -> Value {
    let value = if row == 1 {
        sheet
            .frame
            .columns()
            .get(column - 1)
            .map(|c| json!(c.name()))
            .unwrap_or(Value::Null)
    } else {
        sheet
            .frame
            .columns()
            .get(column - 1)
            .and_then(|c| c.get(row - 2).ok())
            .map(any_to_json)
            .unwrap_or(Value::Null)
    };
    let meta = sheet.cell_metadata.get(&(row, column));
    json!({"cell":format!("{}{}",column_name(column),row),"value":value,"formula":meta.and_then(|m|m.formula.clone()),"format":meta.and_then(|m|m.format.as_ref()).map(|f|json!({"bold":f.bold,"italic":f.italic,"number_format":f.number_format,"background_color":f.background_color,"font_color":f.font_color}))})
}
fn frame_grid(frame: &DataFrame) -> Vec<Vec<Value>> {
    let mut rows = Vec::new();
    if frame.width() == 0 {
        return rows;
    }
    rows.push(
        frame
            .get_column_names()
            .iter()
            .map(|n| json!(n.to_string()))
            .collect(),
    );
    for r in 0..frame.height() {
        rows.push(
            frame
                .columns()
                .iter()
                .map(|c| c.get(r).ok().map(any_to_json).unwrap_or(Value::Null))
                .collect(),
        );
    }
    rows
}
fn grow_grid(grid: &mut Vec<Vec<Value>>, row: usize, column: usize) {
    while grid.len() < row {
        grid.push(Vec::new());
    }
    for r in grid.iter_mut() {
        while r.len() < column {
            r.push(Value::Null);
        }
    }
}
fn grid_frame(mut grid: Vec<Vec<Value>>) -> Result<DataFrame, String> {
    if grid.is_empty() {
        return Ok(DataFrame::empty());
    }
    let width = grid.iter().map(Vec::len).max().unwrap_or(0);
    if width == 0 {
        return Ok(DataFrame::empty());
    }
    for row in &mut grid {
        row.resize(width, Value::Null);
    }
    let headers = (0..width)
        .map(|c| {
            grid[0][c]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("column_{}", c + 1))
        })
        .collect::<Vec<_>>();
    let mut columns = Vec::new();
    for (c, name) in headers.into_iter().enumerate() {
        let vals = grid
            .iter()
            .skip(1)
            .map(|r| r[c].clone())
            .collect::<Vec<_>>();
        let all_num = vals.iter().all(|v| v.is_null() || v.is_number());
        let all_signed_int = vals.iter().all(|v| v.is_null() || v.as_i64().is_some());
        let all_unsigned_int = vals.iter().all(|v| v.is_null() || v.as_u64().is_some());
        let all_bool = vals.iter().all(|v| v.is_null() || v.is_boolean());
        if all_signed_int {
            let v = vals.iter().map(|x| x.as_i64()).collect::<Vec<_>>();
            columns.push(Series::new(name.into(), v).into());
        } else if all_unsigned_int {
            let v = vals.iter().map(|x| x.as_u64()).collect::<Vec<_>>();
            columns.push(Series::new(name.into(), v).into());
        } else if all_num {
            let v = vals.iter().map(|x| x.as_f64()).collect::<Vec<_>>();
            columns.push(Series::new(name.into(), v).into());
        } else if all_bool {
            let v = vals.iter().map(|x| x.as_bool()).collect::<Vec<_>>();
            columns.push(Series::new(name.into(), v).into());
        } else {
            let v = vals
                .iter()
                .map(|x| {
                    if x.is_null() {
                        None
                    } else {
                        Some(
                            x.as_str()
                                .map(str::to_owned)
                                .unwrap_or_else(|| x.to_string()),
                        )
                    }
                })
                .collect::<Vec<_>>();
            columns.push(Series::new(name.into(), v).into());
        }
    }
    DataFrame::new(grid.len() - 1, columns).map_err(|e| format!("excel_sheet_error: {e}"))
}
fn parse_cell(s: &str) -> Result<(usize, usize), String> {
    let s = s.trim().trim_start_matches('$');
    let split = s
        .find(|c: char| c.is_ascii_digit())
        .ok_or_else(|| format!("invalid_cell: {s}"))?;
    let (col, row) = s.split_at(split);
    if col.is_empty() || row.is_empty() || !row.chars().all(|c| c.is_ascii_digit()) {
        return Err(format!("invalid_cell: {s}"));
    }
    let mut column = 0usize;
    for ch in col.chars() {
        if !ch.is_ascii_alphabetic() {
            return Err(format!("invalid_cell: {s}"));
        }
        column = column
            .checked_mul(26)
            .and_then(|n| n.checked_add(ch.to_ascii_uppercase() as usize - 'A' as usize + 1))
            .ok_or_else(|| "invalid_cell: column overflow".to_string())?;
    }
    let row = row
        .parse::<usize>()
        .map_err(|_| format!("invalid_cell: {s}"))?;
    if row == 0 || column == 0 {
        return Err(format!("invalid_cell: {s}"));
    }
    check_area(row, column, 1, 1)?;
    Ok((row, column))
}
fn parse_range(s: &str) -> Result<CellRange, String> {
    let mut p = s.split(':');
    let (a, b) = parse_cell(p.next().unwrap_or(""))?;
    let (c, d) = if let Some(v) = p.next() {
        parse_cell(v)?
    } else {
        (a, b)
    };
    if p.next().is_some() || c < a || d < b {
        return Err(format!("invalid_range: {s}"));
    }
    let area = CellRange {
        start_row: a,
        start_column: b,
        end_row: c,
        end_column: d,
    };
    check_area(a, b, c - a + 1, d - b + 1)?;
    Ok(area)
}
fn check_area(row: usize, col: usize, height: usize, width: usize) -> Result<(), String> {
    let max_row = row.checked_add(height.saturating_sub(1));
    let max_column = col.checked_add(width.saturating_sub(1));
    if row == 0
        || col == 0
        || height == 0
        || width == 0
        || max_row.is_none_or(|value| value > 1_048_576)
        || max_column.is_none_or(|value| value > 16_384)
        || height.saturating_mul(width) > MAX_RANGE_CELLS
    {
        return Err("range_limit: invalid dimensions or range exceeds 100000 cells".into());
    }
    Ok(())
}
fn column_name(mut n: usize) -> String {
    let mut s = String::new();
    while n > 0 {
        n -= 1;
        s.push((b'A' + (n % 26) as u8) as char);
        n /= 26;
    }
    s.chars().rev().collect()
}
fn ranges_overlap(a: CellRange, b: CellRange) -> bool {
    a.start_row <= b.end_row
        && a.end_row >= b.start_row
        && a.start_column <= b.end_column
        && a.end_column >= b.start_column
}
