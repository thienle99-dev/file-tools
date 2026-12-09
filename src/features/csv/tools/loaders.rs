//! CSV/TSV/JSONL/Parquet readers and the bounded URL fetcher.

use crate::features::csv::service::ServiceError;

/// Reads CSV from a path into a DataFrame.
pub(crate) fn read_csv_file(
    path: &str,
    delimiter: &str,
) -> Result<polars::prelude::DataFrame, ServiceError> {
    use polars::prelude::*;

    let mut parse = CsvParseOptions::default();
    if let Some(b) = delimiter.as_bytes().first() {
        parse = parse.with_separator(*b);
    }
    CsvReadOptions::default()
        .with_parse_options(parse)
        .try_into_reader_with_file_path(Some(path.into()))
        .map_err(|e| ServiceError::Engine(e.to_string()))?
        .finish()
        .map_err(|e| ServiceError::Engine(e.to_string()))
}

/// Reads CSV from a string.
pub(crate) fn read_csv_content(
    content: &str,
    delimiter: &str,
    has_header: bool,
) -> Result<polars::prelude::DataFrame, ServiceError> {
    use polars::prelude::*;

    let mut parse = CsvParseOptions::default();
    if let Some(b) = delimiter.as_bytes().first() {
        parse = parse.with_separator(*b);
    }
    CsvReadOptions::default()
        .with_parse_options(parse)
        .with_has_header(has_header)
        .into_reader_with_file_handle(std::io::Cursor::new(content.as_bytes().to_vec()))
        .finish()
        .map_err(|e| ServiceError::Engine(e.to_string()))
}

/// Data formats accepted by `load_data_file`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DataFormat {
    Csv,
    Tsv,
    Jsonl,
    Parquet,
}

/// Resolve the format from an explicit request or the file extension.
pub(crate) fn resolve_data_format(
    path: &str,
    requested: Option<&str>,
) -> Result<DataFormat, ServiceError> {
    let name = match requested {
        Some(value) => value.to_ascii_lowercase(),
        None => std::path::Path::new(path)
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase(),
    };
    match name.as_str() {
        "csv" => Ok(DataFormat::Csv),
        "tsv" => Ok(DataFormat::Tsv),
        "jsonl" | "ndjson" => Ok(DataFormat::Jsonl),
        "parquet" => Ok(DataFormat::Parquet),
        other => Err(ServiceError::UnsupportedFormat(other.to_string())),
    }
}

/// Read a data file into a frame, dispatching on the resolved format.
pub(crate) fn read_data_file(
    path: &str,
    format: DataFormat,
    delimiter: Option<&str>,
) -> Result<polars::prelude::DataFrame, ServiceError> {
    match format {
        DataFormat::Csv => read_csv_file(path, delimiter.unwrap_or(",")),
        DataFormat::Tsv => read_csv_file(path, delimiter.unwrap_or("\t")),
        DataFormat::Jsonl => read_jsonl_file(path),
        DataFormat::Parquet => read_parquet_file(path),
    }
}

/// Read JSON Lines, rejecting nested values that do not fit a table.
pub(crate) fn read_jsonl_file(path: &str) -> Result<polars::prelude::DataFrame, ServiceError> {
    use polars::prelude::*;

    let file = std::fs::File::open(path).map_err(|e| ServiceError::InvalidJsonl(e.to_string()))?;
    let frame = JsonReader::new(file)
        .with_json_format(JsonFormat::JsonLines)
        .finish()
        .map_err(|e| ServiceError::InvalidJsonl(e.to_string()))?;
    reject_nested_columns(&frame, ServiceError::UnsupportedJsonlValue)?;
    Ok(frame)
}

/// Read Parquet, rejecting nested columns that do not fit a table.
pub(crate) fn read_parquet_file(path: &str) -> Result<polars::prelude::DataFrame, ServiceError> {
    use polars::prelude::*;

    let file =
        std::fs::File::open(path).map_err(|e| ServiceError::InvalidParquet(e.to_string()))?;
    let frame = ParquetReader::new(file)
        .finish()
        .map_err(|e| ServiceError::InvalidParquet(e.to_string()))?;
    reject_nested_columns(&frame, ServiceError::UnsupportedParquetDtype)?;
    Ok(frame)
}

pub(crate) fn reject_nested_columns(
    frame: &polars::prelude::DataFrame,
    make: fn(String) -> ServiceError,
) -> Result<(), ServiceError> {
    use polars::prelude::DataType;

    for column in frame.columns() {
        if matches!(column.dtype(), DataType::List(_) | DataType::Struct(_)) {
            return Err(make(column.name().to_string()));
        }
    }
    Ok(())
}

/// Fetch a URL body as text, enforcing a byte ceiling while streaming.
///
/// The ceiling is checked against bytes actually received, so a response without
/// `Content-Length` is still bounded (behavior contract §7.7 / plan §5).
pub(crate) async fn fetch_url_text(url: &str, max_bytes: u64) -> Result<String, ServiceError> {
    use futures_util::StreamExt;

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|e| ServiceError::Engine(format!("http_client: {e}")))?;
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| ServiceError::Engine(format!("http_request: {e}")))?;
    if !resp.status().is_success() {
        return Err(ServiceError::Engine(format!(
            "http_status: {}",
            resp.status()
        )));
    }

    let mut body = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| ServiceError::Engine(format!("http_body: {e}")))?;
        if body.len() as u64 + chunk.len() as u64 > max_bytes {
            return Err(ServiceError::FileTooLarge(max_bytes));
        }
        body.extend_from_slice(&chunk);
    }
    String::from_utf8(body).map_err(|e| ServiceError::Engine(format!("utf8: {e}")))
}
