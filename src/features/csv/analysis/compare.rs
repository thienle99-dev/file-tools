//! Read-only comparison of two CSV sessions by key columns.

use std::collections::{HashMap, HashSet};

use polars::prelude::*;
use serde_json::{json, Value};

use crate::features::csv::engine::transformations::any_to_json;
use crate::features::csv::service::ServiceError;

/// Options for [`compare_sessions`].
pub struct CompareOptions<'a> {
    pub keys: &'a [String],
    pub columns: Option<&'a [String]>,
    pub max_examples: usize,
}

fn cell_text(value: AnyValue<'_>) -> String {
    match value {
        AnyValue::Null => String::new(),
        other => other.to_string(),
    }
}

fn key_of(df: &DataFrame, row: usize, keys: &[String]) -> Result<String, ServiceError> {
    let mut parts = Vec::with_capacity(keys.len());
    for key in keys {
        let column = df
            .column(key)
            .map_err(|_| ServiceError::KeyNotFound(key.clone()))?;
        let value = column
            .get(row)
            .map_err(|e| ServiceError::Engine(e.to_string()))?;
        if matches!(value, AnyValue::Null) {
            return Err(ServiceError::InvalidKey(key.clone()));
        }
        parts.push(cell_text(value));
    }
    Ok(parts.join("\u{1f}"))
}

fn key_json(df: &DataFrame, row: usize, keys: &[String]) -> Value {
    let mut map = serde_json::Map::new();
    for key in keys {
        if let Ok(column) = df.column(key) {
            if let Ok(value) = column.get(row) {
                map.insert(key.clone(), any_to_json(value));
            }
        }
    }
    Value::Object(map)
}

fn row_json(df: &DataFrame, row: usize, columns: &[String]) -> Value {
    let mut map = serde_json::Map::new();
    for name in columns {
        if let Ok(column) = df.column(name) {
            if let Ok(value) = column.get(row) {
                map.insert(name.clone(), any_to_json(value));
            }
        }
    }
    Value::Object(map)
}

/// Index rows by key, rejecting duplicate keys.
fn index_rows(
    df: &DataFrame,
    keys: &[String],
) -> Result<(HashMap<String, usize>, usize), ServiceError> {
    let mut index = HashMap::with_capacity(df.height());
    let mut duplicates = 0usize;
    for row in 0..df.height() {
        let key = key_of(df, row, keys)?;
        if index.insert(key, row).is_some() {
            duplicates += 1;
        }
    }
    Ok((index, duplicates))
}

fn values_equal(
    left: &DataFrame,
    left_row: usize,
    right: &DataFrame,
    right_row: usize,
    column: &str,
) -> Result<bool, ServiceError> {
    let left_column = left
        .column(column)
        .map_err(|_| ServiceError::ColumnNotFound(column.to_string()))?;
    let right_column = right
        .column(column)
        .map_err(|_| ServiceError::ColumnNotFound(column.to_string()))?;
    let left_value = left_column
        .get(left_row)
        .map_err(|e| ServiceError::Engine(e.to_string()))?;
    let right_value = right_column
        .get(right_row)
        .map_err(|e| ServiceError::Engine(e.to_string()))?;
    if left_column.dtype() == right_column.dtype() {
        Ok(left_value == right_value)
    } else {
        Ok(cell_text(left_value) == cell_text(right_value))
    }
}

/// Compare two frames by key columns.
pub fn compare_sessions(
    left: &DataFrame,
    right: &DataFrame,
    options: &CompareOptions<'_>,
) -> Result<Value, ServiceError> {
    if options.keys.is_empty() {
        return Err(ServiceError::InvalidKey(
            "keys must not be empty".to_string(),
        ));
    }
    for key in options.keys {
        if left.column(key).is_err() || right.column(key).is_err() {
            return Err(ServiceError::KeyNotFound(key.clone()));
        }
    }
    if left.height() == 0 && right.height() == 0 {
        return Err(ServiceError::EmptyDataFrame);
    }

    let compare_columns: Vec<String> = match options.columns {
        Some(columns) => {
            for name in columns {
                if left.column(name).is_err() || right.column(name).is_err() {
                    return Err(ServiceError::ColumnNotFound(name.to_string()));
                }
            }
            columns.to_vec()
        }
        None => {
            let right_names: HashSet<&str> = right
                .columns()
                .iter()
                .map(|column| column.name().as_str())
                .collect();
            left.columns()
                .iter()
                .map(|column| column.name().as_str())
                .filter(|name| right_names.contains(name))
                .filter(|name| !options.keys.iter().any(|key| key == name))
                .map(|name| name.to_string())
                .collect()
        }
    };

    let mut warnings: Vec<String> = Vec::new();
    for name in &compare_columns {
        let left_dtype = left
            .column(name)
            .map_err(|_| ServiceError::ColumnNotFound(name.to_string()))?
            .dtype();
        let right_dtype = right
            .column(name)
            .map_err(|_| ServiceError::ColumnNotFound(name.to_string()))?
            .dtype();
        if left_dtype != right_dtype {
            warnings.push(format!("dtype_mismatch: {name}"));
        }
    }

    let (left_index, left_duplicates) = index_rows(left, options.keys)?;
    let (right_index, right_duplicates) = index_rows(right, options.keys)?;
    if left_duplicates + right_duplicates > 0 {
        return Err(ServiceError::DuplicateKey(format!(
            "{} duplicate key rows",
            left_duplicates + right_duplicates
        )));
    }

    let mut only_left = 0usize;
    let mut only_right = 0usize;
    let mut changed = 0usize;
    let mut unchanged = 0usize;
    let mut examples_only_left: Vec<Value> = Vec::new();
    let mut examples_only_right: Vec<Value> = Vec::new();
    let mut examples_changed: Vec<Value> = Vec::new();
    let mut truncated = false;

    for (key, &row) in &left_index {
        match right_index.get(key) {
            None => {
                only_left += 1;
                if examples_only_left.len() < options.max_examples {
                    examples_only_left.push(json!({
                        "key": key_json(left, row, options.keys),
                        "left": row_json(left, row, &compare_columns),
                    }));
                } else {
                    truncated = true;
                }
            }
            Some(&right_row) => {
                let mut differs = false;
                for name in &compare_columns {
                    if !values_equal(left, row, right, right_row, name)? {
                        differs = true;
                        break;
                    }
                }
                if differs {
                    changed += 1;
                    if examples_changed.len() < options.max_examples {
                        examples_changed.push(json!({
                            "key": key_json(left, row, options.keys),
                            "left": row_json(left, row, &compare_columns),
                            "right": row_json(right, right_row, &compare_columns),
                        }));
                    } else {
                        truncated = true;
                    }
                } else {
                    unchanged += 1;
                }
            }
        }
    }

    for (key, &row) in &right_index {
        if !left_index.contains_key(key) {
            only_right += 1;
            if examples_only_right.len() < options.max_examples {
                examples_only_right.push(json!({
                    "key": key_json(right, row, options.keys),
                    "right": row_json(right, row, &compare_columns),
                }));
            } else {
                truncated = true;
            }
        }
    }

    Ok(json!({
        "success": true,
        "only_left": only_left,
        "only_right": only_right,
        "changed": changed,
        "unchanged": unchanged,
        "duplicate_keys": 0,
        "missing_keys": only_left + only_right,
        "examples": {
            "only_left": examples_only_left,
            "only_right": examples_only_right,
            "changed": examples_changed,
        },
        "truncated": truncated,
        "warnings": warnings,
    }))
}

/// Build a diff table: key columns plus a `_diff` marker column.
pub fn diff_frame(
    left: &DataFrame,
    right: &DataFrame,
    options: &CompareOptions<'_>,
) -> Result<DataFrame, ServiceError> {
    let compare_columns: Vec<String> = match options.columns {
        Some(columns) => columns.to_vec(),
        None => {
            let right_names: HashSet<&str> = right
                .columns()
                .iter()
                .map(|column| column.name().as_str())
                .collect();
            left.columns()
                .iter()
                .map(|column| column.name().as_str())
                .filter(|name| right_names.contains(name))
                .filter(|name| !options.keys.iter().any(|key| key == name))
                .map(|name| name.to_string())
                .collect()
        }
    };

    let (left_index, _) = index_rows(left, options.keys)?;
    let (right_index, _) = index_rows(right, options.keys)?;

    let mut key_columns: Vec<Vec<String>> = vec![Vec::new(); options.keys.len()];
    let mut markers: Vec<String> = Vec::new();

    for row in 0..left.height() {
        let key = key_of(left, row, options.keys)?;
        let marker = match right_index.get(&key) {
            None => "only_left",
            Some(&right_row) => {
                let mut differs = false;
                for name in &compare_columns {
                    if !values_equal(left, row, right, right_row, name)? {
                        differs = true;
                        break;
                    }
                }
                if differs {
                    "changed"
                } else {
                    continue;
                }
            }
        };
        for (slot, name) in key_columns.iter_mut().zip(options.keys) {
            let value = left
                .column(name)
                .map_err(|_| ServiceError::KeyNotFound(name.clone()))?
                .get(row)
                .map_err(|e| ServiceError::Engine(e.to_string()))?;
            slot.push(cell_text(value));
        }
        markers.push(marker.to_string());
    }

    for row in 0..right.height() {
        let key = key_of(right, row, options.keys)?;
        if left_index.contains_key(&key) {
            continue;
        }
        for (slot, name) in key_columns.iter_mut().zip(options.keys) {
            let value = right
                .column(name)
                .map_err(|_| ServiceError::KeyNotFound(name.clone()))?
                .get(row)
                .map_err(|e| ServiceError::Engine(e.to_string()))?;
            slot.push(cell_text(value));
        }
        markers.push("only_right".to_string());
    }

    let height = markers.len();
    let mut columns: Vec<Column> = Vec::with_capacity(options.keys.len() + 1);
    for (name, values) in options.keys.iter().zip(key_columns) {
        columns.push(Column::new(PlSmallStr::from_str(name), values));
    }
    columns.push(Column::new(PlSmallStr::from_static("_diff"), markers));
    DataFrame::new(height, columns).map_err(|e| ServiceError::Engine(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> DataFrame {
        df!(
            "id" => [1i64, 2, 3],
            "name" => ["a", "b", "c"],
            "score" => [10i64, 20, 30],
        )
        .unwrap()
    }

    fn options<'a>(keys: &'a [String], columns: Option<&'a [String]>) -> CompareOptions<'a> {
        CompareOptions {
            keys,
            columns,
            max_examples: 10,
        }
    }

    #[test]
    fn reports_added_removed_and_changed_rows() {
        let left = frame();
        let right = df!(
            "id" => [1i64, 2, 4],
            "name" => ["a", "B", "d"],
            "score" => [10i64, 25, 40],
        )
        .unwrap();
        let keys = vec!["id".to_string()];
        let result = compare_sessions(&left, &right, &options(&keys, None)).unwrap();
        assert_eq!(result["only_left"], 1);
        assert_eq!(result["only_right"], 1);
        assert_eq!(result["changed"], 1);
        assert_eq!(result["unchanged"], 1);
        assert_eq!(result["missing_keys"], 2);
        assert_eq!(result["truncated"], false);
    }

    #[test]
    fn rejects_duplicate_keys() {
        let left = df!("id" => [1i64, 1], "v" => [1i64, 2]).unwrap();
        let right = df!("id" => [1i64], "v" => [1i64]).unwrap();
        let keys = vec!["id".to_string()];
        let error = compare_sessions(&left, &right, &options(&keys, None)).unwrap_err();
        assert_eq!(error.code(), "duplicate_key");
    }

    #[test]
    fn rejects_null_keys_and_missing_keys() {
        let left = df!("id" => [Some(1i64), None], "v" => [1i64, 2]).unwrap();
        let right = df!("id" => [1i64], "v" => [1i64]).unwrap();
        let keys = vec!["id".to_string()];
        assert_eq!(
            compare_sessions(&left, &right, &options(&keys, None))
                .unwrap_err()
                .code(),
            "invalid_key"
        );
        let missing = vec!["nope".to_string()];
        assert_eq!(
            compare_sessions(&left, &right, &options(&missing, None))
                .unwrap_err()
                .code(),
            "key_not_found"
        );
    }

    #[test]
    fn diff_frame_marks_each_row() {
        let left = frame();
        let right = df!(
            "id" => [1i64, 2, 4],
            "name" => ["a", "B", "d"],
            "score" => [10i64, 25, 40],
        )
        .unwrap();
        let keys = vec!["id".to_string()];
        let diff = diff_frame(&left, &right, &options(&keys, None)).unwrap();
        assert_eq!(diff.height(), 3);
        let markers: Vec<String> = (0..diff.height())
            .map(|row| {
                diff.column("_diff")
                    .unwrap()
                    .str()
                    .unwrap()
                    .get(row)
                    .unwrap()
                    .to_string()
            })
            .collect();
        assert_eq!(markers, vec!["changed", "only_left", "only_right"]);
    }
}
