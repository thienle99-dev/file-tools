//! Excel workbook export.

use polars::prelude::DataFrame;
/// Write a DataFrame into an XLSX workbook using row-major writes so the
/// workbook can keep its constant-memory mode enabled.
pub(crate) fn write_excel(frame: &DataFrame, file: &mut std::fs::File) -> std::io::Result<()> {
    use rust_xlsxwriter::Workbook;

    validate_excel_dimensions(frame.height(), frame.width())?;

    let mut workbook = Workbook::new();
    let worksheet = workbook.add_worksheet();

    for (col_index, column) in frame.columns().iter().enumerate() {
        worksheet
            .write_string(0, col_index as u16, column.name().as_str())
            .map_err(std::io::Error::other)?;
    }

    for row_index in 0..frame.height() {
        let excel_row = (row_index + 1) as u32;
        for (col_index, column) in frame.columns().iter().enumerate() {
            let excel_col = col_index as u16;
            let value = column.get(row_index).map_err(std::io::Error::other)?;
            crate::shared::spreadsheet::write_xlsx_cell(worksheet, excel_row, excel_col, value)?;
        }
    }

    workbook.save_to_writer(file).map_err(std::io::Error::other)
}

pub(crate) fn validate_excel_dimensions(rows: usize, columns: usize) -> std::io::Result<()> {
    const MAX_ROWS_WITH_HEADER: usize = 1_048_575;
    const MAX_COLUMNS: usize = 16_384;

    if rows > MAX_ROWS_WITH_HEADER || columns > MAX_COLUMNS {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("Excel worksheet limit exceeded: {rows} rows, {columns} columns"),
        ));
    }
    Ok(())
}
