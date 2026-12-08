use std::collections::HashSet;
use std::path::Path;

use calamine::Data;
use polars::prelude::{DataFrame, NamedFrom, Series};

use crate::shared::file_io::write_coordinator::{OwnerId, WriteCoordinator};

use super::types::{
    validate_sheet_names, CellFormat, CellRange, SheetProtectionState, SheetVisibility,
    WorkbookSheet,
};

pub(super) fn range_to_frame(range: &calamine::Range<Data>) -> Result<DataFrame, String> {
    let row_count = range.height();
    if row_count == 0 {
        return Ok(DataFrame::empty());
    }
    let width = range.width();
    if width == 0 {
        return Ok(DataFrame::empty());
    }
    let header = range.rows().next().expect("non-empty worksheet range");
    let mut names = Vec::with_capacity(width);
    let mut unique = HashSet::new();
    for column in 0..width {
        let raw = header.get(column).map(cell_to_string).unwrap_or_default();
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
        let mut non_empty = 0;
        let mut all_numeric = true;
        let mut all_boolean = true;
        let mut has_float = false;
        for row in range.rows().skip(1) {
            let value = row.get(column_index).unwrap_or(&Data::Empty);
            non_empty += usize::from(!matches!(value, Data::Empty));
            all_numeric &= matches!(
                value,
                Data::Empty | Data::Int(_) | Data::Float(_) | Data::DateTime(_)
            );
            all_boolean &= matches!(value, Data::Empty | Data::Bool(_));
            has_float |= matches!(value, Data::Float(_) | Data::DateTime(_));
        }
        if all_numeric && non_empty > 0 && !has_float {
            let typed = range
                .rows()
                .skip(1)
                .map(|row| match row.get(column_index).unwrap_or(&Data::Empty) {
                    Data::Int(number) => Some(*number),
                    _ => None,
                })
                .collect::<Vec<_>>();
            columns.push(Series::new(name.into(), typed).into());
        } else if all_numeric && non_empty > 0 {
            let typed = range
                .rows()
                .skip(1)
                .map(|row| match row.get(column_index).unwrap_or(&Data::Empty) {
                    Data::Int(number) => Some(*number as f64),
                    Data::Float(number) => Some(*number),
                    Data::DateTime(number) => Some(number.as_f64()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            columns.push(Series::new(name.into(), typed).into());
        } else if all_boolean && non_empty > 0 {
            let typed = range
                .rows()
                .skip(1)
                .map(|row| match row.get(column_index).unwrap_or(&Data::Empty) {
                    Data::Bool(value) => Some(*value),
                    _ => None,
                })
                .collect::<Vec<_>>();
            columns.push(Series::new(name.into(), typed).into());
        } else {
            let typed = range
                .rows()
                .skip(1)
                .map(|row| match row.get(column_index).unwrap_or(&Data::Empty) {
                    Data::Empty => None,
                    value => Some(cell_to_string(value)),
                })
                .collect::<Vec<_>>();
            columns.push(Series::new(name.into(), typed).into());
        }
    }
    DataFrame::new(row_count.saturating_sub(1), columns)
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
                write_sheet_to_worksheet(sheet, worksheet)?;
                for (row, height) in &sheet.row_heights {
                    worksheet
                        .set_row_height((*row - 1) as u32, *height)
                        .map_err(std::io::Error::other)?;
                }
                for row in &sheet.hidden_rows {
                    worksheet
                        .set_row_hidden((*row - 1) as u32)
                        .map_err(std::io::Error::other)?;
                }
                for (column, width) in &sheet.column_widths {
                    worksheet
                        .set_column_width((*column - 1) as u16, *width)
                        .map_err(std::io::Error::other)?;
                }
                for column in &sheet.hidden_columns {
                    worksheet
                        .set_column_hidden((*column - 1) as u16)
                        .map_err(std::io::Error::other)?;
                }
                if let Some(freeze) = sheet.freeze_panes {
                    worksheet
                        .set_freeze_panes(freeze.rows as u32, freeze.columns as u16)
                        .map_err(std::io::Error::other)?;
                }
                if let Some(layout) = &sheet.page_layout {
                    worksheet.set_paper_size(layout.paper_size);
                    if layout.orientation == "landscape" {
                        worksheet.set_landscape();
                    } else {
                        worksheet.set_portrait();
                    }
                    worksheet.set_margins(
                        layout.margins[0],
                        layout.margins[1],
                        layout.margins[2],
                        layout.margins[3],
                        -1.0,
                        -1.0,
                    );
                }
                if let Some(area) = sheet.print_area {
                    worksheet
                        .set_print_area(
                            (area.start_row - 1) as u32,
                            (area.start_column - 1) as u16,
                            (area.end_row - 1) as u32,
                            (area.end_column - 1) as u16,
                        )
                        .map_err(std::io::Error::other)?;
                }
                for rule in &sheet.conditional_formats {
                    use rust_xlsxwriter::ConditionalFormatCellRule as Rule;
                    let conditional = match (rule.operator.as_str(), rule.second_value) {
                        ("equal", _) => rust_xlsxwriter::ConditionalFormatCell::new()
                            .set_rule(Rule::EqualTo(rule.value)),
                        ("not_equal", _) => rust_xlsxwriter::ConditionalFormatCell::new()
                            .set_rule(Rule::NotEqualTo(rule.value)),
                        ("greater_than", _) => rust_xlsxwriter::ConditionalFormatCell::new()
                            .set_rule(Rule::GreaterThan(rule.value)),
                        ("greater_or_equal", _) => rust_xlsxwriter::ConditionalFormatCell::new()
                            .set_rule(Rule::GreaterThanOrEqualTo(rule.value)),
                        ("less_than", _) => rust_xlsxwriter::ConditionalFormatCell::new()
                            .set_rule(Rule::LessThan(rule.value)),
                        ("less_or_equal", _) => rust_xlsxwriter::ConditionalFormatCell::new()
                            .set_rule(Rule::LessThanOrEqualTo(rule.value)),
                        ("between", Some(second)) => rust_xlsxwriter::ConditionalFormatCell::new()
                            .set_rule(Rule::Between(rule.value, second)),
                        _ => continue,
                    }
                    .set_format(to_xlsx_format(&rule.format));
                    worksheet
                        .add_conditional_format(
                            (rule.range.start_row - 1) as u32,
                            (rule.range.start_column - 1) as u16,
                            (rule.range.end_row - 1) as u32,
                            (rule.range.end_column - 1) as u16,
                            &conditional,
                        )
                        .map_err(std::io::Error::other)?;
                }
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

fn write_sheet_to_worksheet(
    sheet: &WorkbookSheet,
    worksheet: &mut rust_xlsxwriter::Worksheet,
) -> std::io::Result<()> {
    let frame = &sheet.frame;
    for (column_index, column) in frame.columns().iter().enumerate() {
        if is_merged_cell(&sheet.merged_ranges, 1, column_index + 1) {
            continue;
        }
        let format = sheet
            .cell_metadata
            .get(&(1, column_index + 1))
            .and_then(|meta| meta.format.as_ref())
            .map(to_xlsx_format);
        if let Some(format) = format {
            worksheet
                .write_string_with_format(0, column_index as u16, column.name().as_str(), &format)
                .map_err(std::io::Error::other)?;
        } else {
            worksheet
                .write_string(0, column_index as u16, column.name().as_str())
                .map_err(std::io::Error::other)?;
        }
    }
    for row_index in 0..frame.height() {
        let excel_row = (row_index + 1) as u32;
        for (column_index, column) in frame.columns().iter().enumerate() {
            let key = (excel_row as usize + 1, column_index + 1);
            if is_merged_cell(&sheet.merged_ranges, key.0, key.1) {
                continue;
            }
            let value = column.get(row_index).map_err(std::io::Error::other)?;
            let metadata = sheet.cell_metadata.get(&key);
            let format = metadata
                .and_then(|meta| meta.format.as_ref())
                .map(to_xlsx_format);
            if let Some(formula) = metadata.and_then(|meta| meta.formula.as_deref()) {
                let result = match &format {
                    Some(format) => worksheet.write_formula_with_format(
                        excel_row,
                        column_index as u16,
                        formula,
                        format,
                    ),
                    None => worksheet.write_formula(excel_row, column_index as u16, formula),
                };
                result.map_err(std::io::Error::other)?;
            } else if let Some(format) = &format {
                match value {
                    polars::prelude::AnyValue::Null => worksheet
                        .write_blank(excel_row, column_index as u16, format)
                        .map(|_| ()),
                    polars::prelude::AnyValue::Boolean(value) => worksheet
                        .write_boolean_with_format(excel_row, column_index as u16, value, format)
                        .map(|_| ()),
                    polars::prelude::AnyValue::Float64(value) => worksheet
                        .write_number_with_format(excel_row, column_index as u16, value, format)
                        .map(|_| ()),
                    polars::prelude::AnyValue::Float32(value) => worksheet
                        .write_number_with_format(
                            excel_row,
                            column_index as u16,
                            f64::from(value),
                            format,
                        )
                        .map(|_| ()),
                    polars::prelude::AnyValue::Int64(value) => worksheet
                        .write_number_with_format(
                            excel_row,
                            column_index as u16,
                            value as f64,
                            format,
                        )
                        .map(|_| ()),
                    polars::prelude::AnyValue::UInt64(value) => worksheet
                        .write_number_with_format(
                            excel_row,
                            column_index as u16,
                            value as f64,
                            format,
                        )
                        .map(|_| ()),
                    other => worksheet
                        .write_string_with_format(
                            excel_row,
                            column_index as u16,
                            other.str_value().as_ref(),
                            format,
                        )
                        .map(|_| ()),
                }
                .map_err(std::io::Error::other)?;
            } else {
                crate::shared::spreadsheet::write_xlsx_cell(
                    worksheet,
                    excel_row,
                    column_index as u16,
                    value,
                )?;
            }
        }
    }
    for range in &sheet.merged_ranges {
        let value = cell_string(frame, range.start_row - 1, range.start_column - 1);
        let format = sheet
            .cell_metadata
            .get(&(range.start_row, range.start_column))
            .and_then(|meta| meta.format.as_ref())
            .map(to_xlsx_format)
            .unwrap_or_default();
        worksheet
            .merge_range(
                (range.start_row - 1) as u32,
                (range.start_column - 1) as u16,
                (range.end_row - 1) as u32,
                (range.end_column - 1) as u16,
                &value,
                &format,
            )
            .map_err(std::io::Error::other)?;
    }
    Ok(())
}

fn is_merged_cell(ranges: &[CellRange], row: usize, column: usize) -> bool {
    ranges.iter().any(|range| {
        (range.start_row..=range.end_row).contains(&row)
            && (range.start_column..=range.end_column).contains(&column)
    })
}

fn cell_string(frame: &DataFrame, row: usize, column: usize) -> String {
    if row == 0 {
        return frame
            .columns()
            .get(column)
            .map(|series| series.name().to_string())
            .unwrap_or_default();
    }
    frame
        .columns()
        .get(column)
        .and_then(|series| series.get(row - 1).ok())
        .map(|value| value.str_value().into_owned())
        .unwrap_or_default()
}

fn to_xlsx_format(format: &CellFormat) -> rust_xlsxwriter::Format {
    use rust_xlsxwriter::Color;

    let mut result = rust_xlsxwriter::Format::new();
    if format.bold {
        result = result.set_bold();
    }
    if format.italic {
        result = result.set_italic();
    }
    if let Some(font_name) = &format.font_name {
        result = result.set_font_name(font_name);
    }
    if let Some(font_size) = format.font_size {
        result = result.set_font_size(font_size);
    }
    if let Some(number_format) = &format.number_format {
        result = result.set_num_format(number_format);
    }
    if let Some(color) = format.background_color.as_deref().and_then(parse_color) {
        result = result.set_background_color(Color::RGB(color));
    }
    if let Some(color) = format.font_color.as_deref().and_then(parse_color) {
        result = result.set_font_color(Color::RGB(color));
    }
    if let Some(border) = format.border.as_deref().and_then(parse_border) {
        result = result.set_border(border);
    }
    if let Some(color) = format.border_color.as_deref().and_then(parse_color) {
        result = result.set_border_color(Color::RGB(color));
    }
    if let Some(align) = format.alignment.as_deref().and_then(parse_alignment) {
        result = result.set_align(align);
    }
    if format.wrap_text {
        result = result.set_text_wrap();
    }
    result
}

fn parse_border(value: &str) -> Option<rust_xlsxwriter::FormatBorder> {
    use rust_xlsxwriter::FormatBorder as B;
    Some(match value {
        "none" => B::None,
        "thin" => B::Thin,
        "medium" => B::Medium,
        "dashed" => B::Dashed,
        "dotted" => B::Dotted,
        "thick" => B::Thick,
        "double" => B::Double,
        "hair" => B::Hair,
        _ => return None,
    })
}
fn parse_alignment(value: &str) -> Option<rust_xlsxwriter::FormatAlign> {
    use rust_xlsxwriter::FormatAlign as A;
    Some(match value {
        "general" => A::General,
        "left" => A::Left,
        "center" => A::Center,
        "right" => A::Right,
        "top" => A::Top,
        "bottom" => A::Bottom,
        "vertical_center" => A::VerticalCenter,
        _ => return None,
    })
}

fn parse_color(value: &str) -> Option<u32> {
    let hex = value.strip_prefix('#').unwrap_or(value);
    (hex.len() == 6)
        .then(|| u32::from_str_radix(hex, 16).ok())
        .flatten()
}
