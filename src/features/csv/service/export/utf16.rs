//! UTF-16 encoding of delimited exports.

#[derive(Clone, Copy)]
pub(crate) enum Utf16Endian {
    Little,
    Big,
}

/// Converts the UTF-8 chunks emitted by Polars into UTF-16 without buffering
/// the full export. `utf-16` adds a BOM; explicit endian labels do not.
pub(crate) struct Utf16CsvWriter<'a, W: std::io::Write> {
    inner: &'a mut W,
    endian: Utf16Endian,
    pending: Vec<u8>,
}

impl<'a, W: std::io::Write> Utf16CsvWriter<'a, W> {
    pub(crate) fn new(inner: &'a mut W, endian: Utf16Endian, bom: bool) -> std::io::Result<Self> {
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

    pub(crate) fn finish(self) -> std::io::Result<()> {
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
