//! Shared spreadsheet cell writing used by CSV export and Excel workbooks.

use polars::prelude::AnyValue;
use rust_xlsxwriter::Worksheet;

const EXACT_INTEGER_LIMIT: u64 = 9_007_199_254_740_992;

/// Write one Polars value to an XLSX cell, preserving integers Excel can store
/// exactly and writing larger integers as text.
pub fn write_xlsx_cell(
    worksheet: &mut Worksheet,
    row: u32,
    column: u16,
    value: AnyValue<'_>,
) -> std::io::Result<()> {
    match value {
        AnyValue::Null => Ok(()),
        AnyValue::Boolean(value) => worksheet
            .write_boolean(row, column, value)
            .map(|_| ())
            .map_err(std::io::Error::other),
        AnyValue::Int8(value) => write_number(worksheet, row, column, f64::from(value)),
        AnyValue::Int16(value) => write_number(worksheet, row, column, f64::from(value)),
        AnyValue::Int32(value) => write_number(worksheet, row, column, f64::from(value)),
        AnyValue::Int64(value) if value.unsigned_abs() <= EXACT_INTEGER_LIMIT => {
            write_number(worksheet, row, column, value as f64)
        }
        AnyValue::UInt8(value) => write_number(worksheet, row, column, f64::from(value)),
        AnyValue::UInt16(value) => write_number(worksheet, row, column, f64::from(value)),
        AnyValue::UInt32(value) => write_number(worksheet, row, column, f64::from(value)),
        AnyValue::UInt64(value) if value <= EXACT_INTEGER_LIMIT => {
            write_number(worksheet, row, column, value as f64)
        }
        AnyValue::Float32(value) if value.is_finite() => {
            write_number(worksheet, row, column, f64::from(value))
        }
        AnyValue::Float64(value) if value.is_finite() => {
            write_number(worksheet, row, column, value)
        }
        AnyValue::String(value) => worksheet
            .write_string(row, column, value)
            .map(|_| ())
            .map_err(std::io::Error::other),
        AnyValue::StringOwned(value) => worksheet
            .write_string(row, column, value.as_str())
            .map(|_| ())
            .map_err(std::io::Error::other),
        AnyValue::UInt64(value) => write_string(worksheet, row, column, value.to_string()),
        AnyValue::Int64(value) => write_string(worksheet, row, column, value.to_string()),
        AnyValue::Float32(_) | AnyValue::Float64(_) => Ok(()),
        other => write_string(worksheet, row, column, other.str_value().into_owned()),
    }
}

fn write_number(
    worksheet: &mut Worksheet,
    row: u32,
    column: u16,
    value: f64,
) -> std::io::Result<()> {
    worksheet
        .write_number(row, column, value)
        .map(|_| ())
        .map_err(std::io::Error::other)
}

fn write_string(
    worksheet: &mut Worksheet,
    row: u32,
    column: u16,
    value: String,
) -> std::io::Result<()> {
    worksheet
        .write_string(row, column, value)
        .map(|_| ())
        .map_err(std::io::Error::other)
}
