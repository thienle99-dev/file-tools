//! Bridge between Excel workbook ranges and CSV session DataFrames.
//!
//! Excel row 1 is the sheet header (`WorkbookSheet.frame` column names); data
//! rows start at Excel row 2. The helpers here convert between that layout and
//! a `DataFrame` so a range can become a session and a session can be written
//! back into a workbook without saving the file.

use polars::prelude::DataFrame;
use serde_json::Value;

use super::cells::{frame_grid, grid_frame, grow_grid, parse_cell, parse_range};
use super::types::{CellRange, WorkbookSheet};

/// Largest destination block accepted when writing a session into a sheet.
const MAX_WRITE_CELLS: usize = 20_000_000;

/// Converts an A1 range of a sheet into a DataFrame.
///
/// With `header = true` the first row of the range supplies the column names.
/// With `header = false` the columns are named `column_1..N`.
/// Returns the frame plus warnings for formula cells whose cached value is empty.
pub(super) fn range_to_dataframe(
    sheet: &WorkbookSheet,
    range: &str,
    header: bool,
) -> Result<(DataFrame, Vec<String>), String> {
    let area = parse_range(range)?;
    let height = area.end_row - area.start_row + 1;
    let width = area.end_column - area.start_column + 1;

    // Values read from the sheet frame; row 1 is the sheet header.
    let cell_value = |row: usize, column: usize| -> Value {
        if row == 1 {
            sheet
                .frame
                .columns()
                .get(column - 1)
                .map(|column| Value::String(column.name().to_string()))
                .unwrap_or(Value::Null)
        } else {
            sheet
                .frame
                .columns()
                .get(column - 1)
                .and_then(|column| column.get(row - 2).ok())
                .map(crate::shared::polars_json::any_to_json)
                .unwrap_or(Value::Null)
        }
    };

    let mut warnings = Vec::new();
    let mut grid: Vec<Vec<Value>> = Vec::with_capacity(height);
    for row in area.start_row..=area.end_row {
        let mut values = Vec::with_capacity(width);
        for column in area.start_column..=area.end_column {
            let value = cell_value(row, column);
            if let Some(meta) = sheet.cell_metadata.get(&(row, column)) {
                if meta.formula.is_some() && value.is_null() {
                    warnings.push(format!(
                        "formula_without_value: {}{}",
                        super::ooxml::column_name(column),
                        row
                    ));
                }
            }
            values.push(value);
        }
        grid.push(values);
    }

    if !header {
        // Prepend generated names so `grid_frame` treats the values as data.
        let names = (0..width)
            .map(|index| Value::String(format!("column_{}", index + 1)))
            .collect::<Vec<_>>();
        grid.insert(0, names);
    }
    let frame = grid_frame(grid)?;
    Ok((frame, warnings))
}

/// Writes a frame into a sheet starting at `start_cell`.
///
/// `include_header = true` requires the start cell to be in row 1: the frame's
/// column names replace the sheet header at those columns. With
/// `include_header = false` the start row must be 2 or lower and only data rows
/// are written. Returns `(cells_written, used_range)`.
pub(super) fn write_frame_to_sheet(
    sheet: &mut WorkbookSheet,
    start_cell: &str,
    frame: &DataFrame,
    include_header: bool,
) -> Result<(usize, String), String> {
    let (start_row, start_column) = parse_cell(start_cell)?;
    if include_header && start_row != 1 {
        return Err("invalid_reference: include_header requires a start cell in row 1".to_string());
    }
    if !include_header && start_row < 2 {
        return Err(
            "invalid_reference: writing data rows requires a start cell in row 2 or lower"
                .to_string(),
        );
    }
    if frame.width() == 0 {
        return Err("empty_dataframe: the session has no columns".to_string());
    }

    // Build the block: header row (optional) followed by data rows.
    let mut block = frame_grid(frame);
    if !include_header {
        block.remove(0);
    }
    let height = block.len();
    let width = frame.width();
    let end_row = start_row + height - 1;
    let end_column = start_column + width - 1;
    if end_row > 1_048_576 || end_column > 16_384 {
        return Err(format!(
            "range_limit: destination exceeds the Excel grid ({end_row} rows, {end_column} columns)"
        ));
    }
    if height.saturating_mul(width) > MAX_WRITE_CELLS {
        return Err(format!(
            "range_limit: destination exceeds {MAX_WRITE_CELLS} cells"
        ));
    }
    let destination = CellRange {
        start_row,
        start_column,
        end_row,
        end_column,
    };
    for merged in &sheet.merged_ranges {
        if ranges_overlap(merged, &destination) {
            return Err(format!(
                "invalid_reference: destination overlaps a merged range at {}{}",
                super::ooxml::column_name(merged.start_column),
                merged.start_row
            ));
        }
    }

    let mut grid = frame_grid(&sheet.frame);
    grow_grid(&mut grid, end_row, end_column);
    for (row_offset, values) in block.iter().enumerate() {
        for (column_offset, value) in values.iter().enumerate() {
            let row = start_row + row_offset;
            let column = start_column + column_offset;
            grid[row - 1][column - 1] = value.clone();
            // A written static value replaces any formula that was there.
            sheet.cell_metadata.remove(&(row, column));
        }
    }
    sheet.frame = grid_frame(grid)?;
    let used = format!(
        "A1:{}{}",
        super::ooxml::column_name(sheet.frame.width()),
        sheet.frame.height() + 1
    );
    Ok((height * width, used))
}

fn ranges_overlap(left: &CellRange, right: &CellRange) -> bool {
    left.start_row <= right.end_row
        && right.start_row <= left.end_row
        && left.start_column <= right.end_column
        && right.start_column <= left.end_column
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::excel::types::{
        CellMetadata, SheetProtectionState, SheetVisibility, WorkbookSheet,
    };
    use polars::prelude::*;
    use std::collections::BTreeMap;

    fn sheet_with(frame: DataFrame) -> WorkbookSheet {
        WorkbookSheet {
            name: "Data".to_string(),
            frame,
            visibility: SheetVisibility::Visible,
            protection: SheetProtectionState::Unprotected,
            cell_metadata: BTreeMap::new(),
            merged_ranges: Vec::new(),
            row_heights: BTreeMap::new(),
            column_widths: BTreeMap::new(),
            hidden_rows: Default::default(),
            hidden_columns: Default::default(),
            conditional_formats: Vec::new(),
            freeze_panes: None,
            page_layout: None,
            print_area: None,
        }
    }

    fn sample_frame() -> DataFrame {
        DataFrame::new(
            2,
            vec![
                Series::new("id".into(), &[1i64, 2]).into(),
                Series::new("name".into(), &["An", "Bình"]).into(),
            ],
        )
        .unwrap()
    }

    #[test]
    fn reads_a_range_with_the_first_row_as_header() {
        let sheet = sheet_with(sample_frame());
        let (frame, warnings) = range_to_dataframe(&sheet, "A1:B3", true).unwrap();
        assert!(warnings.is_empty());
        assert_eq!(frame.height(), 2);
        assert_eq!(
            frame
                .get_column_names()
                .iter()
                .map(|n| n.as_str())
                .collect::<Vec<_>>(),
            vec!["id", "name"]
        );
    }

    #[test]
    fn generates_column_names_when_header_is_false() {
        let sheet = sheet_with(sample_frame());
        let (frame, _) = range_to_dataframe(&sheet, "A1:B3", false).unwrap();
        // Every row of the range is data now.
        assert_eq!(frame.height(), 3);
        assert_eq!(
            frame
                .get_column_names()
                .iter()
                .map(|n| n.as_str())
                .collect::<Vec<_>>(),
            vec!["column_1", "column_2"]
        );
    }

    #[test]
    fn warns_about_formulas_without_a_cached_value() {
        let mut sheet = sheet_with(sample_frame());
        // A3 is the null cell (frame row 1); a formula there has no cached value.
        sheet.cell_metadata.insert(
            (3, 1),
            CellMetadata {
                formula: Some("=SUM(A1:A1)".to_string()),
                format: None,
            },
        );
        sheet.frame = DataFrame::new(
            2,
            vec![
                Series::new("id".into(), &[Some(1i64), None]).into(),
                Series::new("name".into(), &["An", "Bình"]).into(),
            ],
        )
        .unwrap();
        let (_, warnings) = range_to_dataframe(&sheet, "A1:B3", true).unwrap();
        assert_eq!(warnings, vec!["formula_without_value: A3".to_string()]);
    }

    #[test]
    fn writes_a_frame_with_its_header_at_a1() {
        let mut sheet = sheet_with(DataFrame::empty());
        let frame = sample_frame();
        let (cells, used) = write_frame_to_sheet(&mut sheet, "A1", &frame, true).unwrap();
        assert_eq!(cells, 6);
        assert_eq!(used, "A1:B3");
        assert_eq!(
            sheet
                .frame
                .get_column_names()
                .iter()
                .map(|n| n.as_str())
                .collect::<Vec<_>>(),
            vec!["id", "name"]
        );
        assert_eq!(sheet.frame.height(), 2);
    }

    #[test]
    fn writes_data_only_below_the_header() {
        let mut sheet = sheet_with(sample_frame());
        let extra = DataFrame::new(1, vec![Series::new("id".into(), &[3i64]).into()]).unwrap();
        // A single-column frame written at A4 adds one data row.
        let (cells, _) = write_frame_to_sheet(&mut sheet, "A4", &extra, false).unwrap();
        assert_eq!(cells, 1);
        assert_eq!(sheet.frame.height(), 3);
    }

    #[test]
    fn rejects_header_and_data_start_cells_that_do_not_fit() {
        let mut sheet = sheet_with(sample_frame());
        let frame = sample_frame();
        let error = write_frame_to_sheet(&mut sheet, "A2", &frame, true).unwrap_err();
        assert!(error.starts_with("invalid_reference:"), "{error}");
        let error = write_frame_to_sheet(&mut sheet, "A1", &frame, false).unwrap_err();
        assert!(error.starts_with("invalid_reference:"), "{error}");
    }

    #[test]
    fn rejects_a_destination_overlapping_a_merged_range() {
        let mut sheet = sheet_with(DataFrame::empty());
        sheet.merged_ranges.push(CellRange {
            start_row: 1,
            start_column: 1,
            end_row: 2,
            end_column: 2,
        });
        let error = write_frame_to_sheet(&mut sheet, "A1", &sample_frame(), true).unwrap_err();
        assert!(error.starts_with("invalid_reference:"), "{error}");
        assert!(error.contains("merged range"), "{error}");
    }

    #[test]
    fn clears_formulas_of_written_cells() {
        let mut sheet = sheet_with(DataFrame::empty());
        sheet.cell_metadata.insert(
            (2, 1),
            CellMetadata {
                formula: Some("=1+1".to_string()),
                format: None,
            },
        );
        write_frame_to_sheet(&mut sheet, "A1", &sample_frame(), true).unwrap();
        // A static value replaced the formula in A2.
        assert!(!sheet.cell_metadata.contains_key(&(2, 1)));
    }
}
