//! Export a session frame to delimited, JSON, Excel, HTML and Markdown files.

mod excel;
mod text;
mod utf16;

#[cfg(test)]
pub(crate) use excel::validate_excel_dimensions;
pub(crate) use excel::write_excel;
pub(crate) use text::{render_html, render_markdown};
pub(crate) use utf16::{Utf16CsvWriter, Utf16Endian};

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

    /// Write an arbitrary frame to an XLSX file through the write coordinator.
    ///
    /// Used by tools that produce several derived frames (for example a split
    /// by column value) without creating a session per output file.
    pub(crate) fn export_frame_to_excel(
        &self,
        frame: &DataFrame,
        path: &std::path::Path,
    ) -> Result<PathBuf, ServiceError> {
        let owner = OwnerId(format!("split-excel:{}", uuid::Uuid::new_v4()));
        self.coordinator
            .write(path, &owner, true, |file| write_excel(frame, file))
            .map_err(|error| ServiceError::Engine(format!("save_failed: {error}")))
    }
}
