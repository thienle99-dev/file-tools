//! CSV reader configuration for the bench command.

use std::path::PathBuf;
use std::sync::Arc;

use polars::prelude::*;

/// CSV reader tuning options for the bench command.
#[derive(Debug, Clone, Copy, Default)]
pub struct ReadOptions {
    pub threads: Option<usize>,
    pub rechunk: bool,
    pub low_memory: bool,
    pub fixture_schema: bool,
    pub chunk_size: Option<usize>,
}

/// Arrow IPC cache options for the bench command.
#[derive(Debug, Clone, Default)]
pub struct CacheOptions {
    pub dir: Option<PathBuf>,
    pub max_bytes: u64,
}

/// Read CSV from a path.
pub(super) fn read_csv(path: &std::path::Path, read: &ReadOptions) -> Result<DataFrame, String> {
    CsvReadOptions::default()
        .with_n_threads(read.threads)
        .with_rechunk(read.rechunk)
        .with_low_memory(read.low_memory)
        .with_chunk_size(read.chunk_size.unwrap_or(1 << 18))
        .with_schema(read.fixture_schema.then(|| {
            Arc::new(Schema::from_iter([
                Field::new("id".into(), DataType::Int64),
                Field::new("name".into(), DataType::String),
                Field::new("category".into(), DataType::String),
                Field::new("amount".into(), DataType::Float64),
                Field::new("qty".into(), DataType::Int64),
                Field::new("constant".into(), DataType::Int64),
                Field::new("mixed".into(), DataType::String),
                Field::new("emoji".into(), DataType::String),
                Field::new("note".into(), DataType::String),
            ]))
        }))
        .try_into_reader_with_file_path(Some(path.to_path_buf()))
        .map_err(|e| e.to_string())?
        .finish()
        .map_err(|e| e.to_string())
}
