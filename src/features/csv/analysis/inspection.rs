//! Read-only inspection and descriptive analytics for active CSV sessions.

use std::collections::{HashMap, HashSet};

use polars::prelude::{AnyValue, DataFrame};
use serde_json::{json, Map, Value};

use crate::features::csv::engine::transformations::any_to_json;

const MAX_PAGE_ROWS: usize = 500;
const MAX_SAMPLE_ROWS: usize = 1_000_000;
const MAX_TRACKED_VALUES: usize = 100_000;

pub fn preview_data(
    frame: &DataFrame,
    columns: Option<&[String]>,
    offset: usize,
    limit: usize,
    head_rows: usize,
    tail_rows: usize,
) -> Result<Value, String> {
    if limit == 0 {
        return Err("invalid_limit: must be at least 1".into());
    }
    let selected = select_columns(frame, columns)?;
    let height = selected.height();
    let offset = offset.min(height);
    let page_len = limit.min(MAX_PAGE_ROWS).min(height.saturating_sub(offset));
    Ok(json!({
        "rows_total": frame.height(),
        "columns": selected.get_column_names().iter().map(|name| name.to_string()).collect::<Vec<_>>(),
        "offset": offset,
        "limit": page_len,
        "page": rows_to_json(&selected, offset, page_len),
        "head": rows_to_json(&selected, 0, head_rows.min(100)),
        "tail": rows_to_json(&selected, height.saturating_sub(tail_rows.min(100)), tail_rows.min(100)),
    }))
}

pub fn get_schema(frame: &DataFrame) -> Value {
    let columns = frame
        .columns()
        .iter()
        .map(|column| {
            let null_count = column.null_count();
            json!({
                "name": column.name().to_string(),
                "dtype": format!("{:?}", column.dtype()),
                "nullable": null_count > 0,
                "null_count": null_count,
            })
        })
        .collect::<Vec<_>>();
    json!({"rows": frame.height(), "columns": columns})
}

pub fn describe_data(frame: &DataFrame, max_rows: usize) -> Result<Value, String> {
    let sample_rows = bounded_sample_size(frame, max_rows)?;
    let columns = frame
        .columns()
        .iter()
        .map(|column| column_summary(column, sample_rows, 10))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(json!({
        "rows_total": frame.height(),
        "rows_described": sample_rows,
        "sampled": sample_rows < frame.height(),
        "columns": columns,
    }))
}

pub fn get_unique_values(
    frame: &DataFrame,
    column_name: &str,
    max_values: usize,
    include_frequency: bool,
) -> Result<Value, String> {
    if max_values == 0 {
        return Err("invalid_max_values: must be at least 1".into());
    }
    let column = frame
        .column(column_name)
        .map_err(|_| format!("column_not_found: {column_name}"))?;
    let mut frequencies = HashMap::<String, (Value, usize)>::new();
    let mut values_truncated = false;
    for index in 0..frame.height() {
        let value = any_to_json(column.get(index).unwrap_or(AnyValue::Null));
        let key = serde_json::to_string(&value).unwrap_or_else(|_| value.to_string());
        if let Some((_, count)) = frequencies.get_mut(&key) {
            *count += 1;
        } else if frequencies.len() < MAX_TRACKED_VALUES {
            frequencies.insert(key, (value, 1));
        } else {
            values_truncated = true;
        }
    }
    let unique_count = frequencies.len();
    let mut values = frequencies.into_iter().collect::<Vec<_>>();
    let returned = values.len().min(max_values.min(1000));
    let compare_values =
        |(left_key, (_, left_count)): &(String, (Value, usize)),
         (right_key, (_, right_count)): &(String, (Value, usize))| {
            right_count
                .cmp(left_count)
                .then_with(|| left_key.cmp(right_key))
        };
    if values.len() > returned {
        values.select_nth_unstable_by(returned, compare_values);
        values.truncate(returned);
    }
    values.sort_by(compare_values);
    let values = values
        .into_iter()
        .take(returned)
        .map(|(_, (value, count))| {
            if include_frequency {
                json!({"value": value, "count": count})
            } else {
                value
            }
        })
        .collect::<Vec<_>>();
    Ok(json!({
        "column": column_name,
        "rows": frame.height(),
        "unique_count_lower_bound": unique_count,
        "values": values,
        "truncated": values_truncated || unique_count > returned,
    }))
}

/// Profile a session: overview, per-column summaries, optional correlations and
/// outliers, and a data-quality score.
///
/// `include_correlations` / `include_outliers` reuse the analytics helpers
/// directly, so a `profile_data` call records exactly one audit entry at the
/// tool layer and never nests audit entries.
pub fn profile_data(
    frame: &DataFrame,
    max_rows: usize,
    include_correlations: bool,
    include_outliers: bool,
) -> Result<Value, String> {
    let sample_rows = bounded_sample_size(frame, max_rows)?;
    let mut column_profiles = Vec::with_capacity(frame.width());
    let mut rows_with_nulls = 0usize;
    let mut duplicate_rows = 0usize;
    let mut seen_rows = HashSet::<[u8; 32]>::new();
    let mut null_cells = 0usize;

    for row_index in 0..sample_rows {
        let mut hasher = blake3::Hasher::new();
        let mut has_null = false;
        for column in frame.columns() {
            let value = any_to_json(column.get(row_index).unwrap_or(AnyValue::Null));
            has_null |= value.is_null();
            let name = column.name().as_bytes();
            let encoded = serde_json::to_vec(&value).unwrap_or_default();
            hasher.update(&(name.len() as u64).to_le_bytes());
            hasher.update(name);
            hasher.update(&(encoded.len() as u64).to_le_bytes());
            hasher.update(&encoded);
        }
        if has_null {
            rows_with_nulls += 1;
        }
        if !seen_rows.insert(*hasher.finalize().as_bytes()) {
            duplicate_rows += 1;
        }
    }

    for column in frame.columns() {
        let summary = column_summary(column, sample_rows, 5)?;
        let null_count = summary["null_count"].as_u64().unwrap_or(0) as usize;
        null_cells += null_count;
        column_profiles.push(summary);
    }
    let total_cells = sample_rows.saturating_mul(frame.width());
    let mut profile = Map::new();
    profile.insert(
        "overview".into(),
        json!({
            "rows": frame.height(),
            "columns": frame.width(),
            "rows_profiled": sample_rows,
            "sampled": sample_rows < frame.height(),
            "null_cells": null_cells,
            "null_cell_percent": percent(null_cells, total_cells),
            "rows_with_nulls": rows_with_nulls,
            "duplicate_rows": duplicate_rows,
            "duplicate_row_percent": percent(duplicate_rows, sample_rows),
        }),
    );
    profile.insert("columns".into(), json!(column_profiles));
    if include_correlations {
        let correlations = crate::features::csv::analysis::analytics::get_correlation_matrix(
            frame, "pearson", None, None,
        )?;
        profile.insert(
            "correlations".into(),
            correlations["correlation_matrix"].clone(),
        );
    }
    if include_outliers {
        let outliers =
            crate::features::csv::analysis::analytics::detect_outliers(frame, None, "iqr", 1.5)?;
        profile.insert("outliers".into(), outliers);
    }
    let quality = crate::features::csv::analysis::validation::check_data_quality(frame, None)?;
    profile.insert(
        "data_quality_score".into(),
        quality["quality_results"]["overall_score"].clone(),
    );
    Ok(Value::Object(profile))
}

fn select_columns(frame: &DataFrame, columns: Option<&[String]>) -> Result<DataFrame, String> {
    let Some(columns) = columns else {
        return Ok(frame.clone());
    };
    if columns.is_empty() {
        return Err("invalid_columns: provide at least one column".into());
    }
    let mut seen = HashSet::new();
    for name in columns {
        if !seen.insert(name) {
            return Err(format!("duplicate_column: {name}"));
        }
        if frame.column(name).is_err() {
            return Err(format!("column_not_found: {name}"));
        }
    }
    frame
        .select(columns.iter().map(String::as_str))
        .map_err(|error| format!("inspection_error: {error}"))
}

fn rows_to_json(frame: &DataFrame, start: usize, count: usize) -> Vec<Value> {
    (start..start.saturating_add(count).min(frame.height()))
        .map(|row| {
            let mut record = Map::new();
            for column in frame.columns() {
                record.insert(
                    column.name().to_string(),
                    any_to_json(column.get(row).unwrap_or(AnyValue::Null)),
                );
            }
            Value::Object(record)
        })
        .collect()
}

fn bounded_sample_size(frame: &DataFrame, max_rows: usize) -> Result<usize, String> {
    if max_rows == 0 {
        return Err("invalid_max_rows: must be at least 1".into());
    }
    Ok(frame.height().min(max_rows.min(MAX_SAMPLE_ROWS)))
}

fn column_summary(
    column: &polars::prelude::Column,
    rows: usize,
    top_n: usize,
) -> Result<Value, String> {
    let mut null_count = 0usize;
    let mut frequencies = HashMap::<String, (Value, usize)>::new();
    let mut numeric = Vec::new();
    let mut unique_truncated = false;
    for index in 0..rows {
        let raw = column
            .get(index)
            .map_err(|error| format!("inspection_error: {error}"))?;
        let value = any_to_json(raw.clone());
        if value.is_null() {
            null_count += 1;
            continue;
        }
        if let Some(number) = numeric_value(&raw) {
            if number.is_finite() {
                numeric.push(number);
            }
        }
        let key = serde_json::to_string(&value).unwrap_or_else(|_| value.to_string());
        if let Some((_, count)) = frequencies.get_mut(&key) {
            *count += 1;
        } else if frequencies.len() < MAX_TRACKED_VALUES {
            frequencies.insert(key, (value, 1));
        } else {
            unique_truncated = true;
        }
    }
    numeric.sort_by(f64::total_cmp);
    let numeric_count = numeric.len();
    let mean = (numeric_count > 0).then(|| numeric.iter().sum::<f64>() / numeric_count as f64);
    let median = if numeric_count == 0 {
        None
    } else if numeric_count % 2 == 1 {
        Some(numeric[numeric_count / 2])
    } else {
        Some((numeric[numeric_count / 2 - 1] + numeric[numeric_count / 2]) / 2.0)
    };
    let std_dev = mean.map(|mean| {
        (numeric
            .iter()
            .map(|value| (value - mean).powi(2))
            .sum::<f64>()
            / numeric_count as f64)
            .sqrt()
    });
    let min = numeric.first().copied();
    let max = numeric.last().copied();
    let mut top_values = frequencies.into_iter().collect::<Vec<_>>();
    let unique_count = top_values.len();
    let compare_values =
        |(left_key, (_, left_count)): &(String, (Value, usize)),
         (right_key, (_, right_count)): &(String, (Value, usize))| {
            right_count
                .cmp(left_count)
                .then_with(|| left_key.cmp(right_key))
        };
    if top_values.len() > top_n {
        top_values.select_nth_unstable_by(top_n, compare_values);
        top_values.truncate(top_n);
    }
    top_values.sort_by(compare_values);
    let top_values = top_values
        .into_iter()
        .map(|(_, (value, count))| json!({"value": value, "count": count}))
        .collect::<Vec<_>>();
    let count = rows.saturating_sub(null_count);
    Ok(json!({
        "name": column.name().to_string(),
        "dtype": format!("{:?}", column.dtype()),
        "count": count,
        "null_count": null_count,
        "unique_count_lower_bound": unique_count,
        "unique_truncated": unique_truncated,
        "min": min,
        "max": max,
        "mean": mean,
        "median": median,
        "std_dev": std_dev,
        "top_values": top_values,
    }))
}

fn numeric_value(value: &AnyValue<'_>) -> Option<f64> {
    match value {
        AnyValue::Int8(value) => Some(f64::from(*value)),
        AnyValue::Int16(value) => Some(f64::from(*value)),
        AnyValue::Int32(value) => Some(f64::from(*value)),
        AnyValue::Int64(value) => Some(*value as f64),
        AnyValue::UInt8(value) => Some(f64::from(*value)),
        AnyValue::UInt16(value) => Some(f64::from(*value)),
        AnyValue::UInt32(value) => Some(f64::from(*value)),
        AnyValue::UInt64(value) => Some(*value as f64),
        AnyValue::Float32(value) => Some(f64::from(*value)),
        AnyValue::Float64(value) => Some(*value),
        _ => None,
    }
}

fn percent(count: usize, total: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        (count as f64 / total as f64) * 100.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use polars::df;

    #[test]
    fn preview_supports_column_selection_head_tail_and_pagination() {
        let frame = df!("id" => [1, 2, 3, 4], "name" => ["a", "b", "c", "d"]).unwrap();
        let result = preview_data(&frame, Some(&["name".to_string()]), 1, 2, 1, 1).unwrap();
        assert_eq!(result["page"].as_array().unwrap().len(), 2);
        assert_eq!(result["page"][0]["name"], "b");
        assert_eq!(result["head"][0]["name"], "a");
        assert_eq!(result["tail"][0]["name"], "d");
        assert_eq!(result["columns"][0], "name");
    }

    #[test]
    fn schema_reports_dtypes_and_observed_nulls() {
        let frame = df!("value" => [Some(1i64), None, Some(3)], "tag" => ["x", "y", "x"]).unwrap();
        let schema = get_schema(&frame);
        assert_eq!(schema["columns"][0]["dtype"], "Int64");
        assert_eq!(schema["columns"][0]["nullable"], true);
        assert_eq!(schema["columns"][0]["null_count"], 1);
        assert_eq!(schema["columns"][1]["nullable"], false);
    }

    #[test]
    fn describe_and_unique_values_return_statistics_and_frequencies() {
        let frame = df!(
            "score" => [Some(1i64), Some(2), Some(3), None],
            "group" => ["a", "a", "b", "a"]
        )
        .unwrap();
        let description = describe_data(&frame, 100).unwrap();
        assert_eq!(description["columns"][0]["null_count"], 1);
        assert_eq!(description["columns"][0]["mean"], 2.0);
        assert_eq!(description["columns"][0]["median"], 2.0);
        let unique = get_unique_values(&frame, "group", 10, true).unwrap();
        assert_eq!(unique["unique_count_lower_bound"], 2);
        assert_eq!(unique["values"][0]["value"], "a");
        assert_eq!(unique["values"][0]["count"], 3);
    }

    #[test]
    fn partial_top_value_selection_preserves_count_and_lexical_tie_order() {
        let frame = df!("v" => ["b", "a", "c", "b", "a", "b", "d", "d", "d", "c"]).unwrap();
        let unique = get_unique_values(&frame, "v", 2, true).unwrap();
        assert_eq!(unique["unique_count_lower_bound"], 4);
        assert_eq!(unique["values"].as_array().unwrap().len(), 2);
        assert_eq!(unique["values"][0], json!({"value":"b", "count":3}));
        assert_eq!(unique["values"][1], json!({"value":"d", "count":3}));

        let labels = (0..12)
            .map(|value| format!("{value:02}"))
            .collect::<Vec<_>>();
        let frame = df!("label" => labels).unwrap();
        let summary = describe_data(&frame, 100).unwrap();
        let top = summary["columns"][0]["top_values"].as_array().unwrap();
        assert_eq!(top.len(), 10);
        assert_eq!(top[0]["value"], "00");
        assert_eq!(top[9]["value"], "09");
    }

    #[test]
    fn profile_counts_null_cells_and_duplicate_rows() {
        let frame = df!(
            "id" => [Some(1i64), Some(1), Some(2)],
            "tag" => [Some("a"), Some("a"), None]
        )
        .unwrap();
        let profile = profile_data(&frame, 100, true, true).unwrap();
        assert_eq!(profile["overview"]["null_cells"], 1);
        assert_eq!(profile["overview"]["rows_with_nulls"], 1);
        assert_eq!(profile["overview"]["duplicate_rows"], 1);
        assert_eq!(profile["overview"]["rows"], 3);
        assert_eq!(profile["overview"]["columns"], 2);
        assert_eq!(profile["columns"].as_array().unwrap().len(), 2);
        assert!(profile["correlations"]["id"]["id"].is_number());
        assert!(profile["outliers"]["total_outliers"].is_number());
        assert!(profile["data_quality_score"].as_f64().unwrap().is_finite());
    }

    #[test]
    fn profile_omits_correlations_and_outliers_when_disabled() {
        let frame = df!("x" => [1.0, 2.0, 3.0], "y" => [3.0, 2.0, 1.0]).unwrap();
        let profile = profile_data(&frame, 100, false, false).unwrap();
        assert!(profile.get("correlations").is_none());
        assert!(profile.get("outliers").is_none());
        assert!(profile["data_quality_score"].as_f64().unwrap().is_finite());
    }

    #[test]
    fn profile_handles_text_only_frames() {
        let frame = df!("tag" => ["a", "b", "a"]).unwrap();
        let profile = profile_data(&frame, 100, true, true).unwrap();
        assert!(profile["correlations"].as_object().unwrap().is_empty());
        assert_eq!(profile["outliers"]["total_outliers"], 0);
        assert!(profile["data_quality_score"].as_f64().unwrap().is_finite());
    }
}
