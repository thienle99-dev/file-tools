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

/// UTF-8 byte-order mark.
const UTF8_BOM: [u8; 3] = [0xef, 0xbb, 0xbf];
/// UTF-16 little-endian byte-order mark.
const UTF16_LE_BOM: [u8; 2] = [0xff, 0xfe];
/// UTF-16 big-endian byte-order mark.
const UTF16_BE_BOM: [u8; 2] = [0xfe, 0xff];

/// Normalizes an encoding label: lowercase, `_` becomes `-`.
pub(crate) fn normalize_encoding(encoding: &str) -> String {
    encoding.trim().to_ascii_lowercase().replace('_', "-")
}

/// True when the label is one of the encodings accepted for CSV/TSV import.
pub(crate) fn is_supported_import_encoding(encoding: &str) -> bool {
    matches!(
        normalize_encoding(encoding).as_str(),
        "utf-8" | "utf8" | "utf-8-sig" | "utf-16" | "utf16" | "utf-16-le" | "utf-16-be"
    )
}

/// Decodes CSV/TSV bytes to a string for the given encoding.
///
/// Supported: `utf-8`, `utf-8-sig`, `utf-16`, `utf-16-le`, `utf-16-be`. Decoding
/// is strict: a bad byte sequence returns `invalid_encoding`/`decode_error`
/// rather than substituting characters. `utf-16` requires a BOM to pick the byte
/// order; the explicit endian labels strip a matching BOM when present.
pub(crate) fn decode_bytes(bytes: &[u8], encoding: &str) -> Result<String, ServiceError> {
    let label = normalize_encoding(encoding);
    match label.as_str() {
        "utf-8" | "utf8" => {
            // Tolerate a UTF-8 BOM; the parser does not want it in the header.
            let body = bytes.strip_prefix(&UTF8_BOM).unwrap_or(bytes);
            String::from_utf8(body.to_vec()).map_err(|error| {
                ServiceError::InvalidEncoding(format!(
                    "utf-8 byte {}",
                    error.utf8_error().valid_up_to()
                ))
            })
        }
        "utf-8-sig" => {
            let body = bytes.strip_prefix(&UTF8_BOM).unwrap_or(bytes);
            String::from_utf8(body.to_vec()).map_err(|error| {
                ServiceError::InvalidEncoding(format!(
                    "utf-8-sig byte {}",
                    error.utf8_error().valid_up_to()
                ))
            })
        }
        "utf-16" | "utf16" => {
            if let Some(body) = bytes.strip_prefix(&UTF16_LE_BOM) {
                decode_utf16(body, true)
            } else if let Some(body) = bytes.strip_prefix(&UTF16_BE_BOM) {
                decode_utf16(body, false)
            } else {
                Err(ServiceError::EncodingBomRequired(
                    "utf-16 needs a BOM to choose the byte order".to_string(),
                ))
            }
        }
        "utf-16-le" => {
            let body = bytes.strip_prefix(&UTF16_LE_BOM).unwrap_or(bytes);
            decode_utf16(body, true)
        }
        "utf-16-be" => {
            let body = bytes.strip_prefix(&UTF16_BE_BOM).unwrap_or(bytes);
            decode_utf16(body, false)
        }
        other => Err(ServiceError::UnsupportedEncoding(other.to_string())),
    }
}

/// Decodes UTF-16 code units, rejecting odd byte counts and unpaired surrogates.
fn decode_utf16(bytes: &[u8], little_endian: bool) -> Result<String, ServiceError> {
    if !bytes.len().is_multiple_of(2) {
        return Err(ServiceError::DecodeError(format!(
            "utf-16 body has an odd byte count ({})",
            bytes.len()
        )));
    }
    let units = bytes.as_chunks::<2>().0.iter().map(|pair| {
        if little_endian {
            u16::from_le_bytes(*pair)
        } else {
            u16::from_be_bytes(*pair)
        }
    });
    let mut text = String::with_capacity(bytes.len() / 2);
    for (index, decoded) in char::decode_utf16(units).enumerate() {
        match decoded {
            Ok(ch) => text.push(ch),
            Err(error) => {
                return Err(ServiceError::DecodeError(format!(
                    "utf-16 code unit {} is invalid: {error}",
                    index
                )))
            }
        }
    }
    Ok(text)
}

/// Reads a CSV/TSV file, decoding bytes with `encoding` before parsing.
///
/// The byte limit is enforced on the raw bytes before decoding, and the decoded
/// text is bounded too so a small input cannot expand into a huge string.
pub(crate) fn read_csv_file_with_encoding(
    path: &str,
    delimiter: &str,
    encoding: &str,
    max_bytes: u64,
    has_header: bool,
) -> Result<polars::prelude::DataFrame, ServiceError> {
    let metadata = std::fs::metadata(path)
        .map_err(|error| ServiceError::InvalidEncoding(format!("{path}: {error}")))?;
    if metadata.len() > max_bytes {
        return Err(ServiceError::FileTooLarge(max_bytes));
    }
    let bytes = std::fs::read(path)
        .map_err(|error| ServiceError::InvalidEncoding(format!("{path}: {error}")))?;
    let text = decode_bytes(&bytes, encoding)?;
    // UTF-8 is the widest case; cap the decoded text so a small input cannot
    // expand without bound.
    if text.len() as u64 > max_bytes.saturating_mul(2) {
        return Err(ServiceError::FileTooLarge(max_bytes));
    }
    read_csv_content(&text, delimiter, has_header)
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

/// Fetch a URL body as bytes, enforcing a byte ceiling while streaming.
pub(crate) async fn fetch_url_bytes(url: &str, max_bytes: u64) -> Result<Vec<u8>, ServiceError> {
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
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Encodes text as UTF-16 with the given endianness, optionally with a BOM.
    fn utf16(text: &str, little_endian: bool, bom: bool) -> Vec<u8> {
        let mut bytes = Vec::new();
        if bom {
            bytes.extend_from_slice(if little_endian {
                &UTF16_LE_BOM
            } else {
                &UTF16_BE_BOM
            });
        }
        for unit in text.encode_utf16() {
            let pair = if little_endian {
                unit.to_le_bytes()
            } else {
                unit.to_be_bytes()
            };
            bytes.extend_from_slice(&pair);
        }
        bytes
    }

    #[test]
    fn decodes_utf8_with_and_without_bom() {
        let text = "name,dept\nAn,Eng\n";
        assert_eq!(decode_bytes(text.as_bytes(), "utf-8").unwrap(), text);
        assert_eq!(decode_bytes(text.as_bytes(), "utf8").unwrap(), text);

        let mut with_bom = UTF8_BOM.to_vec();
        with_bom.extend_from_slice(text.as_bytes());
        assert_eq!(decode_bytes(&with_bom, "utf-8").unwrap(), text);
        assert_eq!(decode_bytes(&with_bom, "utf-8-sig").unwrap(), text);
    }

    #[test]
    fn decodes_utf16_le_and_be_with_vietnamese_and_emoji() {
        let text = "tên,phòng\nNguyễn,Phòng Đào Tạo 🚀\n";
        for little_endian in [true, false] {
            let bytes = utf16(text, little_endian, false);
            let label = if little_endian {
                "utf-16-le"
            } else {
                "utf-16-be"
            };
            assert_eq!(decode_bytes(&bytes, label).unwrap(), text, "{label}");
        }
    }

    #[test]
    fn utf16_needs_a_bom_but_accepts_either_endianness() {
        let text = "a,b\n1,2\n";
        let le = utf16(text, true, true);
        let be = utf16(text, false, true);
        assert_eq!(decode_bytes(&le, "utf-16").unwrap(), text);
        assert_eq!(decode_bytes(&be, "utf-16").unwrap(), text);

        let no_bom = utf16(text, true, false);
        let error = decode_bytes(&no_bom, "utf-16").unwrap_err();
        assert_eq!(error.code(), "encoding_bom_required");
    }

    #[test]
    fn explicit_endian_strips_a_matching_bom() {
        let text = "a,b\n1,2\n";
        let le = utf16(text, true, true);
        assert_eq!(decode_bytes(&le, "utf-16-le").unwrap(), text);
        let be = utf16(text, false, true);
        assert_eq!(decode_bytes(&be, "utf-16-be").unwrap(), text);
    }

    #[test]
    fn rejects_bad_bytes_and_unsupported_labels() {
        let bad_utf8 = [0x61, 0xff, 0x62];
        assert_eq!(
            decode_bytes(&bad_utf8, "utf-8").unwrap_err().code(),
            "invalid_encoding"
        );

        let odd = utf16("ab", true, true);
        let mut odd_body = odd.clone();
        odd_body.pop();
        assert_eq!(
            decode_bytes(&odd_body, "utf-16-le").unwrap_err().code(),
            "decode_error"
        );

        // An unpaired surrogate is invalid UTF-16.
        let lone_surrogate = [0x00, 0xd8];
        assert_eq!(
            decode_bytes(&lone_surrogate, "utf-16-le")
                .unwrap_err()
                .code(),
            "decode_error"
        );

        assert_eq!(
            decode_bytes(b"x", "windows-1252").unwrap_err().code(),
            "unsupported_encoding"
        );
    }

    #[test]
    fn supported_labels_cover_the_documented_set() {
        for label in [
            "utf-8",
            "utf8",
            "utf-8-sig",
            "utf-16",
            "utf16",
            "utf-16-le",
            "utf-16-be",
            "UTF-16_LE",
        ] {
            assert!(is_supported_import_encoding(label), "{label}");
        }
        assert!(!is_supported_import_encoding("windows-1252"));
        assert!(!is_supported_import_encoding("shift-jis"));
    }

    #[test]
    fn reads_a_utf16_tsv_file_and_parses_columns() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.tsv");
        let text = "name\tdept\nAn\tEng\nBình\tSales\n";
        std::fs::write(&path, utf16(text, true, true)).unwrap();

        let frame =
            read_csv_file_with_encoding(path.to_str().unwrap(), "\t", "utf-16", 1024 * 1024, true)
                .unwrap();
        assert_eq!(frame.height(), 2);
        assert_eq!(frame.width(), 2);
        assert_eq!(
            frame
                .get_column_names()
                .iter()
                .map(|c| c.as_str())
                .collect::<Vec<_>>(),
            vec!["name", "dept"]
        );
    }

    #[test]
    fn rejects_a_file_over_the_byte_limit_before_decoding() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big.csv");
        std::fs::write(&path, "a,b\n1,2\n").unwrap();
        let error =
            read_csv_file_with_encoding(path.to_str().unwrap(), ",", "utf-8", 2, true).unwrap_err();
        assert_eq!(error.code(), "file_too_large");
    }
}
