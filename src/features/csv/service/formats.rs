use super::*;

impl CsvService {
    /// Export the current frame to `path` in `format` (`csv`, `tsv`, `json`,
    /// `html`, `markdown`, `parquet`).
    ///
    /// `F` operation: writes through the shared write coordinator. An unsupported
    /// format is rejected before any file is touched.
    pub async fn export(
        &self,
        session_id: &str,
        path: &std::path::Path,
        format: &str,
    ) -> Result<PathBuf, ServiceError> {
        self.export_with_encoding(session_id, path, format, "utf-8")
            .await
    }

    /// Export text-delimited data using UTF-8 or one of the supported UTF-16
    /// byte orders. Non-delimited formats accept UTF-8 only.
    pub async fn export_with_encoding(
        &self,
        session_id: &str,
        path: &std::path::Path,
        format: &str,
        encoding: &str,
    ) -> Result<PathBuf, ServiceError> {
        let handle = self.sessions.get(session_id).await?;
        let session = handle.read().await;
        let frame = session.frame().ok_or(ServiceError::EmptyDataFrame)?;
        let owner = OwnerId::csv_session(session_id);

        // Validate the format before acquiring the write.
        let fmt = format.to_ascii_lowercase();
        let encoding = encoding.trim().to_ascii_lowercase().replace('_', "-");
        let utf16 = match encoding.as_str() {
            "utf-8" | "utf8" => None,
            "utf-16" if matches!(fmt.as_str(), "csv" | "tsv") => {
                Some(if cfg!(target_endian = "little") {
                    Utf16Endian::Little
                } else {
                    Utf16Endian::Big
                })
            }
            "utf-16-le" if matches!(fmt.as_str(), "csv" | "tsv") => Some(Utf16Endian::Little),
            "utf-16-be" if matches!(fmt.as_str(), "csv" | "tsv") => Some(Utf16Endian::Big),
            "utf-16" | "utf-16-le" | "utf-16-be" if fmt == "excel" => {
                return Err(ServiceError::FormatMismatch(format!(
                    "encoding: {encoding}"
                )))
            }
            _ => {
                return Err(ServiceError::FormatMismatch(format!(
                    "encoding: {encoding}"
                )))
            }
        };
        if !matches!(
            fmt.as_str(),
            "csv" | "tsv" | "json" | "excel" | "html" | "markdown" | "parquet"
        ) {
            return Err(ServiceError::FormatMismatch(format.to_string()));
        }

        // A same-session export may reuse the source's write ownership. Keep
        // its delimited file format intact when the destination resolves to
        // the loaded source path; other formats must use a separate target.
        if let Some(source) = session.state.file_path.as_deref() {
            let source =
                crate::shared::file_io::atomic_write::normalize(std::path::Path::new(source));
            let destination = crate::shared::file_io::atomic_write::normalize(path);
            if source == destination {
                let expected = if std::path::Path::new(&source)
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("tsv"))
                {
                    "tsv"
                } else {
                    "csv"
                };
                if fmt != expected {
                    return Err(ServiceError::FormatMismatch(format!(
                        "source_format_mismatch: expected {expected}, got {fmt}"
                    )));
                }
            }
        }

        let (key, _timing) = self
            .coordinator
            .write_profiled(path, &owner, true, |file| {
                use polars::prelude::SerWriter;
                use std::io::Write;
                let mut clone = (*frame).clone();
                match fmt.as_str() {
                    "csv" | "tsv" => {
                        let separator = if fmt == "tsv" { b'\t' } else { b',' };
                        if let Some(endian) = utf16 {
                            let mut writer =
                                Utf16CsvWriter::new(file, endian, encoding == "utf-16")?;
                            polars::prelude::CsvWriter::new(&mut writer)
                                .with_separator(separator)
                                .include_header(true)
                                .finish(&mut clone)
                                .map_err(std::io::Error::other)?;
                            writer.finish()
                        } else {
                            polars::prelude::CsvWriter::new(file)
                                .with_separator(separator)
                                .include_header(true)
                                .finish(&mut clone)
                                .map_err(std::io::Error::other)
                        }
                    }
                    "json" => polars::prelude::JsonWriter::new(file)
                        .with_json_format(polars::prelude::JsonFormat::Json)
                        .finish(&mut clone)
                        .map_err(std::io::Error::other),
                    "parquet" => polars::prelude::ParquetWriter::new(file)
                        .finish(&mut clone)
                        .map(|_| ())
                        .map_err(std::io::Error::other),
                    "excel" => write_excel(&clone, file),
                    "html" => {
                        let text = render_html(&clone);
                        file.write_all(text.as_bytes())
                            .map_err(std::io::Error::other)
                    }
                    "markdown" => {
                        let text = render_markdown(&clone);
                        file.write_all(text.as_bytes())
                            .map_err(std::io::Error::other)
                    }
                    _ => unreachable!("format validated above"),
                }
            })?;
        Ok(key)
    }
}

/// Escape a string for HTML text content.
fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

/// Render a cell as plain text (null → empty string).
fn cell_text(col: &polars::prelude::Column, i: usize) -> String {
    use polars::prelude::AnyValue;
    match col.get(i).unwrap_or(AnyValue::Null) {
        AnyValue::Null => String::new(),
        v => format!("{v}"),
    }
}

#[derive(Clone, Copy)]
pub(super) enum Utf16Endian {
    Little,
    Big,
}

/// Converts the UTF-8 chunks emitted by Polars into UTF-16 without buffering
/// the full export. `utf-16` adds a BOM; explicit endian labels do not.
pub(super) struct Utf16CsvWriter<'a, W: std::io::Write> {
    inner: &'a mut W,
    endian: Utf16Endian,
    pending: Vec<u8>,
}

impl<'a, W: std::io::Write> Utf16CsvWriter<'a, W> {
    pub(super) fn new(inner: &'a mut W, endian: Utf16Endian, bom: bool) -> std::io::Result<Self> {
        if bom {
            inner.write_all(match endian {
                Utf16Endian::Little => &[0xff, 0xfe],
                Utf16Endian::Big => &[0xfe, 0xff],
            })?;
        }
        Ok(Self {
            inner,
            endian,
            pending: Vec::with_capacity(4),
        })
    }

    pub(super) fn finish(self) -> std::io::Result<()> {
        if !self.pending.is_empty() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "incomplete UTF-8 sequence in delimited export",
            ));
        }
        self.inner.flush()
    }
}

impl<W: std::io::Write> std::io::Write for Utf16CsvWriter<'_, W> {
    fn write(&mut self, input: &[u8]) -> std::io::Result<usize> {
        let mut bytes = std::mem::take(&mut self.pending);
        bytes.extend_from_slice(input);
        let mut pending = Vec::new();
        let text = match std::str::from_utf8(&bytes) {
            Ok(text) => text,
            Err(error) if error.error_len().is_none() => {
                let valid = error.valid_up_to();
                pending = bytes.split_off(valid);
                std::str::from_utf8(&bytes).map_err(std::io::Error::other)?
            }
            Err(error) => return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, error)),
        };

        let mut encoded = Vec::with_capacity(text.len() * 2);
        for unit in text.encode_utf16() {
            let bytes = match self.endian {
                Utf16Endian::Little => unit.to_le_bytes(),
                Utf16Endian::Big => unit.to_be_bytes(),
            };
            encoded.extend_from_slice(&bytes);
        }
        self.inner.write_all(&encoded)?;
        self.pending = pending;
        Ok(input.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

/// Write a DataFrame into an XLSX workbook using row-major writes so the
/// workbook can keep its constant-memory mode enabled.
pub(super) fn write_excel(frame: &DataFrame, file: &mut std::fs::File) -> std::io::Result<()> {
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

pub(super) fn validate_excel_dimensions(rows: usize, columns: usize) -> std::io::Result<()> {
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

/// Render a frame as a standalone HTML table.
pub(super) fn render_html(df: &DataFrame) -> String {
    let mut out = String::from(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"><title>CSV export</title></head><body>\n<table border=\"1\">\n<thead><tr>",
    );
    for c in df.columns() {
        out.push_str(&format!("<th>{}</th>", html_escape(c.name().as_str())));
    }
    out.push_str("</tr></thead>\n<tbody>\n");
    for i in 0..df.height() {
        out.push_str("<tr>");
        for c in df.columns() {
            out.push_str(&format!("<td>{}</td>", html_escape(&cell_text(c, i))));
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</tbody>\n</table>\n</body></html>\n");
    out
}

/// Escape a string for a Markdown table cell (pipes and newlines).
fn md_escape(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

/// Render a frame as a GitHub-flavored Markdown table.
pub(super) fn render_markdown(df: &DataFrame) -> String {
    let mut out = String::new();
    // Header row.
    out.push('|');
    for c in df.columns() {
        out.push_str(&format!(" {} |", md_escape(c.name().as_str())));
    }
    out.push('\n');
    // Separator row.
    out.push('|');
    for _ in df.columns() {
        out.push_str(" --- |");
    }
    out.push('\n');
    // Body rows.
    for i in 0..df.height() {
        out.push('|');
        for c in df.columns() {
            out.push_str(&format!(" {} |", md_escape(&cell_text(c, i))));
        }
        out.push('\n');
    }
    out
}
