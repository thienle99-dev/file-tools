use std::collections::HashSet;
use std::path::Path;

use calamine::Data;
use polars::prelude::{DataFrame, NamedFrom, Series};

use crate::shared::file_io::write_coordinator::{OwnerId, WriteCoordinator};

use super::types::{SheetProtectionState, SheetVisibility, WorkbookSheet, validate_sheet_names};

pub(super) fn range_to_frame(range: &calamine::Range<Data>) -> Result<DataFrame, String> {
    let rows = range.rows().collect::<Vec<_>>();
    if rows.is_empty() {
        return Ok(DataFrame::empty());
    }
    let width = rows.iter().map(|row| row.len()).max().unwrap_or(0);
    if width == 0 {
        return Ok(DataFrame::empty());
    }
    let mut names = Vec::with_capacity(width);
    let mut unique = HashSet::new();
    for column in 0..width {
        let raw = rows[0].get(column).map(cell_to_string).unwrap_or_default();
        let base = if raw.trim().is_empty() {
            format!("column_{}", column + 1)
        } else {
            raw.trim().to_string()
        };
        let mut name = base.clone();
        let mut suffix = 2;
        while !unique.insert(name.to_lowercase()) {
            name = format!("{base}_{suffix}");
            suffix += 1;
        }
        names.push(name);
    }

    let mut columns = Vec::with_capacity(width);
    for (column_index, name) in names.into_iter().enumerate() {
        let values = rows
            .iter()
            .skip(1)
            .map(|row| row.get(column_index).unwrap_or(&Data::Empty))
            .collect::<Vec<_>>();
        let non_empty = values
            .iter()
            .filter(|value| !matches!(value, Data::Empty))
            .count();
        let all_numeric = values.iter().all(|value| {
            matches!(
                value,
                Data::Empty | Data::Int(_) | Data::Float(_) | Data::DateTime(_)
            )
        });
        let all_boolean = values
            .iter()
            .all(|value| matches!(value, Data::Empty | Data::Bool(_)));
        let has_float = values
            .iter()
            .any(|value| matches!(value, Data::Float(_) | Data::DateTime(_)));
        if all_numeric && non_empty > 0 && !has_float {
            let typed = values
                .iter()
                .map(|value| match value {
                    Data::Int(number) => Some(*number),
                    _ => None,
                })
                .collect::<Vec<_>>();
            columns.push(Series::new(name.into(), typed).into());
        } else if all_numeric && non_empty > 0 {
            let typed = values
                .iter()
                .map(|value| match value {
                    Data::Int(number) => Some(*number as f64),
                    Data::Float(number) => Some(*number),
                    Data::DateTime(number) => Some(number.as_f64()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            columns.push(Series::new(name.into(), typed).into());
        } else if all_boolean && non_empty > 0 {
            let typed = values
                .iter()
                .map(|value| match value {
                    Data::Bool(value) => Some(*value),
                    _ => None,
                })
                .collect::<Vec<_>>();
            columns.push(Series::new(name.into(), typed).into());
        } else {
            let typed = values
                .iter()
                .map(|value| match value {
                    Data::Empty => None,
                    value => Some(cell_to_string(value)),
                })
                .collect::<Vec<_>>();
            columns.push(Series::new(name.into(), typed).into());
        }
    }
    DataFrame::new(rows.len().saturating_sub(1), columns)
        .map_err(|error| format!("excel_sheet_error: {error}"))
}

fn cell_to_string(value: &Data) -> String {
    match value {
        Data::Empty => String::new(),
        Data::Int(value) => value.to_string(),
        Data::Float(value) => value.to_string(),
        Data::String(value) | Data::DateTimeIso(value) | Data::DurationIso(value) => value.clone(),
        Data::Bool(value) => value.to_string(),
        Data::DateTime(value) => value.as_f64().to_string(),
        Data::Error(value) => format!("{value:?}"),
    }
}

pub(super) fn write_xlsx(
    coordinator: &WriteCoordinator,
    path: &Path,
    sheets: &[WorkbookSheet],
    owner: &OwnerId,
    release_after: bool,
) -> Result<(), String> {
    if sheets.is_empty() {
        return Err("empty_workbook: at least one worksheet is required".into());
    }
    if !sheets
        .iter()
        .any(|sheet| sheet.visibility == SheetVisibility::Visible)
    {
        return Err("last_visible_sheet: at least one worksheet must remain visible".into());
    }
    let mut seen = HashSet::new();
    for sheet in sheets {
        validate_sheet_names(std::slice::from_ref(&sheet.name))?;
        if !seen.insert(sheet.name.to_lowercase()) {
            return Err(format!("duplicate_sheet_name: {}", sheet.name));
        }
        if sheet.frame.height() > 1_048_575 || sheet.frame.width() > 16_384 {
            return Err(format!("excel_dimensions_exceeded: {}", sheet.name));
        }
    }
    coordinator
        .write(path, owner, release_after, |file| {
            let mut workbook = rust_xlsxwriter::Workbook::new();
            for sheet in sheets {
                let worksheet = workbook.add_worksheet();
                worksheet
                    .set_name(&sheet.name)
                    .map_err(std::io::Error::other)?;
                write_frame_to_worksheet(&sheet.frame, worksheet)?;
                match sheet.visibility {
                    SheetVisibility::Visible => {}
                    SheetVisibility::Hidden => {
                        worksheet.set_hidden(true);
                    }
                    SheetVisibility::VeryHidden => {
                        worksheet.set_very_hidden(true);
                    }
                }
                if let SheetProtectionState::Protected(protection) = &sheet.protection {
                    if let Some(password) = &protection.password {
                        worksheet.protect_with_password(password);
                    } else {
                        worksheet.protect();
                    }
                }
            }
            if let Some(index) = sheets
                .iter()
                .position(|sheet| sheet.visibility == SheetVisibility::Visible)
            {
                workbook
                    .worksheet_from_index(index)
                    .map_err(std::io::Error::other)?
                    .set_active(true);
            }
            workbook.save_to_writer(file).map_err(std::io::Error::other)
        })
        .map(|_| ())
        .map_err(|error| format!("excel_write_error: {error}"))
}

fn write_frame_to_worksheet(
    frame: &DataFrame,
    worksheet: &mut rust_xlsxwriter::Worksheet,
) -> std::io::Result<()> {
    for (column_index, column) in frame.columns().iter().enumerate() {
        worksheet
            .write_string(0, column_index as u16, column.name().as_str())
            .map_err(std::io::Error::other)?;
    }
    for row_index in 0..frame.height() {
        let excel_row = (row_index + 1) as u32;
        for (column_index, column) in frame.columns().iter().enumerate() {
            let value = column.get(row_index).map_err(std::io::Error::other)?;
            crate::shared::spreadsheet::write_xlsx_cell(
                worksheet,
                excel_row,
                column_index as u16,
                value,
            )?;
        }
    }
    Ok(())
}
