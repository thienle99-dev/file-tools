//! Schema, quality and anomaly checks for CSV sessions.

use std::collections::HashSet;

use polars::prelude::{AnyValue, DataFrame, DataType};
use serde_json::{json, Map, Value};

use crate::features::csv::engine::transformations::any_to_json;

const MAX_RETURNED_ROWS: usize = 1_000;

#[derive(Hash, PartialEq, Eq)]
enum JsonScalarKey {
    Null,
    Bool(bool),
    Number(serde_json::Number),
    String(String),
}

fn json_scalar_key(value: &Value) -> Option<JsonScalarKey> {
    match value {
        Value::Null => Some(JsonScalarKey::Null),
        Value::Bool(value) => Some(JsonScalarKey::Bool(*value)),
        Value::Number(value) => Some(JsonScalarKey::Number(value.clone())),
        Value::String(value) => Some(JsonScalarKey::String(value.clone())),
        Value::Array(_) | Value::Object(_) => None,
    }
}
const DEFAULT_QUALITY_RULES: &[&str] = &[
    "completeness",
    "duplicates",
    "data_types",
    "outliers",
    "consistency",
];
const QUALITY_RULES: &[&str] = &[
    "completeness",
    "duplicates",
    "uniqueness",
    "data_types",
    "outliers",
    "consistency",
];
const ANOMALY_METHODS: &[&str] = &["statistical", "pattern", "missing"];

pub fn validate_schema(frame: &DataFrame, schema: &Value) -> Result<Value, String> {
    let rules = schema.as_object().ok_or_else(|| {
        "invalid_schema: schema must be an object keyed by column name".to_string()
    })?;
    let mut errors = Vec::new();
    for (column_name, column_rules) in rules {
        let Some(rule_map) = column_rules.as_object() else {
            errors.push(schema_error(
                column_name,
                None,
                "schema",
                "column rules must be an object",
            ));
            continue;
        };
        let Some(column) = frame.column(column_name).ok() else {
            errors.push(schema_error(
                column_name,
                None,
                "column",
                "column does not exist",
            ));
            continue;
        };
        let dtype = column.dtype();

        if let Some(expected) = rule_map.get("type") {
            let Some(expected) = expected.as_str() else {
                errors.push(schema_error(
                    column_name,
                    None,
                    "type",
                    "expected type must be a string",
                ));
                continue;
            };
            if !supported_type(expected) {
                errors.push(schema_error(
                    column_name,
                    None,
                    "type",
                    &format!("unsupported schema type: {expected}"),
                ));
            } else if !type_matches(dtype, expected) {
                errors.push(schema_error(
                    column_name,
                    None,
                    "type",
                    &format!("expected {expected}, found {dtype:?}"),
                ));
            }
        }

        if rule_map
            .get("nullable")
            .is_some_and(|value| !value.is_boolean())
        {
            errors.push(schema_error(
                column_name,
                None,
                "nullable",
                "nullable must be a boolean",
            ));
        }
        let nullable = rule_map
            .get("nullable")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        if !nullable && column.null_count() > 0 {
            for row in 0..frame.height() {
                if matches!(column.get(row), Ok(AnyValue::Null)) {
                    errors.push(schema_error(
                        column_name,
                        Some(row),
                        "nullable",
                        "null value is not allowed",
                    ));
                }
            }
        }

        for bound in ["min", "max"] {
            if let Some(expected) = rule_map.get(bound) {
                let Some(expected) = expected.as_f64() else {
                    errors.push(schema_error(
                        column_name,
                        None,
                        bound,
                        "bound must be numeric",
                    ));
                    continue;
                };
                if !dtype.is_numeric() {
                    errors.push(schema_error(
                        column_name,
                        None,
                        bound,
                        "numeric bound requires a numeric column",
                    ));
                    continue;
                }
                for row in 0..frame.height() {
                    let value = column.get(row).ok().and_then(value_as_f64);
                    if let Some(value) = value {
                        let violated = if bound == "min" {
                            value < expected
                        } else {
                            value > expected
                        };
                        if violated {
                            errors.push(schema_error(
                                column_name,
                                Some(row),
                                bound,
                                &format!("value {value} violates {bound} {expected}"),
                            ));
                        }
                    }
                }
            }
        }

        if let Some(pattern) = rule_map.get("pattern") {
            let Some(pattern) = pattern.as_str() else {
                errors.push(schema_error(
                    column_name,
                    None,
                    "pattern",
                    "pattern must be a string",
                ));
                continue;
            };
            if !matches!(dtype, DataType::String) {
                errors.push(schema_error(
                    column_name,
                    None,
                    "pattern",
                    "pattern rule requires a string column",
                ));
            } else {
                match regex::Regex::new(pattern) {
                    Ok(regex) => {
                        for row in 0..frame.height() {
                            if let Ok(AnyValue::String(value)) = column.get(row) {
                                if !regex.is_match(value) {
                                    errors.push(schema_error(
                                        column_name,
                                        Some(row),
                                        "pattern",
                                        "value does not match pattern",
                                    ));
                                }
                            }
                        }
                    }
                    Err(error) => errors.push(schema_error(
                        column_name,
                        None,
                        "pattern",
                        &format!("invalid pattern: {error}"),
                    )),
                }
            }
        }

        if let Some(allowed) = rule_map.get("values") {
            let Some(allowed) = allowed.as_array() else {
                errors.push(schema_error(
                    column_name,
                    None,
                    "values",
                    "values must be an array",
                ));
                continue;
            };
            let allowed = allowed
                .iter()
                .filter_map(json_scalar_key)
                .collect::<HashSet<_>>();
            for row in 0..frame.height() {
                let value = column.get(row).map(any_to_json).unwrap_or(Value::Null);
                if !value.is_null()
                    && json_scalar_key(&value).is_none_or(|key| !allowed.contains(&key))
                {
                    errors.push(schema_error(
                        column_name,
                        Some(row),
                        "values",
                        "value is outside the allowed set",
                    ));
                }
            }
        }

        if rule_map.get("unique").and_then(Value::as_bool) == Some(true) {
            let mut seen = HashSet::new();
            for row in 0..frame.height() {
                let value = column.get(row).map(any_to_json).unwrap_or(Value::Null);
                let key = serde_json::to_string(&value).unwrap_or_default();
                if !seen.insert(key) {
                    errors.push(schema_error(
                        column_name,
                        Some(row),
                        "unique",
                        "duplicate value",
                    ));
                }
            }
        }
        if rule_map
            .get("unique")
            .is_some_and(|value| !value.is_boolean())
        {
            errors.push(schema_error(
                column_name,
                None,
                "unique",
                "unique must be a boolean",
            ));
        }

        for (rule, minimum) in [("min_length", true), ("max_length", false)] {
            if let Some(limit) = rule_map.get(rule) {
                let Some(limit) = limit.as_u64().map(|n| n as usize) else {
                    errors.push(schema_error(
                        column_name,
                        None,
                        rule,
                        "length limit must be a non-negative integer",
                    ));
                    continue;
                };
                if !matches!(dtype, DataType::String) {
                    errors.push(schema_error(
                        column_name,
                        None,
                        rule,
                        "length rule requires a string column",
                    ));
                    continue;
                }
                for row in 0..frame.height() {
                    if let Ok(AnyValue::String(value)) = column.get(row) {
                        let length = value.chars().count();
                        if (minimum && length < limit) || (!minimum && length > limit) {
                            errors.push(schema_error(
                                column_name,
                                Some(row),
                                rule,
                                &format!("string length {length} violates {rule} {limit}"),
                            ));
                        }
                    }
                }
            }
        }

        // Keep malformed per-column rule maps explicit rather than silently accepting typos.
        for key in rule_map.keys() {
            if ![
                "type",
                "nullable",
                "min",
                "max",
                "pattern",
                "values",
                "unique",
                "min_length",
                "max_length",
            ]
            .contains(&key.as_str())
            {
                errors.push(schema_error(
                    column_name,
                    None,
                    key,
                    "unsupported schema rule",
                ));
            }
        }
    }

    let error_count = errors.len();
    Ok(json!({
        "is_valid": errors.is_empty(),
        "summary": {"columns_checked": rules.len(), "errors": error_count},
        "validation_errors": errors,
    }))
}

pub fn check_data_quality(
    frame: &DataFrame,
    selected_rules: Option<&[String]>,
) -> Result<Value, String> {
    let rules = selected_rules
        .map(|v| v.iter().map(String::as_str).collect::<Vec<_>>())
        .unwrap_or_else(|| DEFAULT_QUALITY_RULES.to_vec());
    if rules.is_empty() {
        return Err("invalid_rules: provide at least one quality rule".into());
    }
    for rule in &rules {
        if !QUALITY_RULES.contains(rule) {
            return Err(format!("unsupported_quality_rule: {rule}"));
        }
    }

    let mut checks = Vec::new();
    let mut scores = Vec::new();
    let total_cells = frame.height().saturating_mul(frame.width());
    for rule in rules {
        let (score, details, issue) = match rule {
            "completeness" => {
                let nulls: usize = frame.columns().iter().map(|c| c.null_count()).sum();
                let score = if total_cells == 0 {
                    0.0
                } else {
                    ratio(total_cells.saturating_sub(nulls), total_cells) * 100.0
                };
                (
                    score,
                    json!({"null_cells": nulls, "total_cells": total_cells}),
                    nulls > 0,
                )
            }
            "duplicates" => {
                let duplicates = duplicate_row_count(frame);
                let score = if frame.height() == 0 {
                    0.0
                } else {
                    ratio(frame.height().saturating_sub(duplicates), frame.height()) * 100.0
                };
                (
                    score,
                    json!({"duplicate_rows": duplicates, "rows": frame.height()}),
                    duplicates > 0,
                )
            }
            "uniqueness" => {
                let mut duplicates = 0usize;
                for column in frame.columns() {
                    let mut seen = HashSet::new();
                    for row in 0..frame.height() {
                        let value = column.get(row).map(any_to_json).unwrap_or(Value::Null);
                        if !value.is_null()
                            && !seen.insert(serde_json::to_string(&value).unwrap_or_default())
                        {
                            duplicates += 1;
                        }
                    }
                }
                let values = frame.height().saturating_mul(frame.width());
                let score = if values == 0 {
                    0.0
                } else {
                    ratio(values.saturating_sub(duplicates), values) * 100.0
                };
                (
                    score,
                    json!({"duplicate_values": duplicates}),
                    duplicates > 0,
                )
            }
            "data_types" => (
                100.0,
                json!({"columns": frame.width(), "dtypes": frame.columns().iter().map(|c| format!("{:?}", c.dtype())).collect::<Vec<_>>()}),
                false,
            ),
            "outliers" => {
                let outliers = numeric_outlier_count(frame);
                let count = frame
                    .columns()
                    .iter()
                    .filter(|c| c.dtype().is_numeric())
                    .map(|c| c.len() - c.null_count())
                    .sum::<usize>();
                let score = if count == 0 {
                    100.0
                } else {
                    ratio(count.saturating_sub(outliers), count) * 100.0
                };
                (
                    score,
                    json!({"outlier_values": outliers, "numeric_values": count}),
                    outliers > 0,
                )
            }
            "consistency" => {
                let inconsistent = frame.columns().iter().map(|column| {
                    (0..frame.height()).filter(|row| matches!(column.get(*row), Ok(AnyValue::Float32(v)) if !v.is_finite()) || matches!(column.get(*row), Ok(AnyValue::Float64(v)) if !v.is_finite())).count()
                }).sum::<usize>();
                let score = if total_cells == 0 {
                    0.0
                } else {
                    ratio(total_cells.saturating_sub(inconsistent), total_cells) * 100.0
                };
                (
                    score,
                    json!({"non_finite_values": inconsistent}),
                    inconsistent > 0,
                )
            }
            _ => unreachable!(),
        };
        scores.push(score);
        checks.push(json!({"rule": rule, "score": score, "passed": !issue, "details": details}));
    }
    let score = if scores.is_empty() {
        0.0
    } else {
        scores.iter().sum::<f64>() / scores.len() as f64
    };
    let issues = checks
        .iter()
        .filter(|check| check["passed"] == false)
        .map(|check| json!({"rule": check["rule"], "details": check["details"]}))
        .collect::<Vec<_>>();
    let level = if total_cells == 0 {
        "No data"
    } else if score >= 90.0 {
        "Excellent"
    } else if score >= 75.0 {
        "Good"
    } else if score >= 50.0 {
        "Fair"
    } else {
        "Poor"
    };
    let recommendations = issues
        .iter()
        .map(|issue| match issue["rule"].as_str().unwrap_or("") {
            "completeness" => "Review or fill missing values.",
            "duplicates" => "Review duplicate rows.",
            "uniqueness" => "Review duplicate values in columns that should be unique.",
            "outliers" => "Review numeric outliers before analysis.",
            "consistency" => "Normalize non-finite values before export.",
            _ => "Review data types.",
        })
        .collect::<Vec<_>>();
    Ok(
        json!({"quality_results": {"overall_score": score, "checks": checks, "issues": issues, "recommendations": recommendations, "quality_level": level}}),
    )
}

pub fn find_anomalies(
    frame: &DataFrame,
    columns: Option<&[String]>,
    sensitivity: f64,
    methods: Option<&[String]>,
) -> Result<Value, String> {
    if !sensitivity.is_finite() || !(0.0..=1.0).contains(&sensitivity) {
        return Err("invalid_sensitivity: must be finite and between 0 and 1".into());
    }
    let methods = methods
        .map(|v| v.iter().map(String::as_str).collect::<Vec<_>>())
        .unwrap_or_else(|| ANOMALY_METHODS.to_vec());
    if methods.is_empty() {
        return Err("invalid_methods: provide at least one method".into());
    }
    for method in &methods {
        if !ANOMALY_METHODS.contains(method) {
            return Err(format!("unsupported_anomaly_method: {method}"));
        }
    }
    let selected = match columns {
        Some([]) => return Err("invalid_columns: provide at least one column".into()),
        Some(names) => {
            for name in names {
                if frame.column(name).is_err() {
                    return Err(format!("column_not_found: {name}"));
                }
            }
            names.to_vec()
        }
        None => frame
            .columns()
            .iter()
            .map(|c| c.name().to_string())
            .collect(),
    };
    let threshold = 5.0 - 3.0 * sensitivity;
    let mut by_method = Map::new();
    let mut by_column = Map::new();
    let mut all_rows = HashSet::new();
    let mut cell_count = 0usize;
    for method in &methods {
        let mut method_rows = HashSet::new();
        let mut method_cells = 0usize;
        for name in &selected {
            let column = frame
                .column(name)
                .map_err(|_| format!("column_not_found: {name}"))?;
            let mut rows = Vec::new();
            match *method {
                "missing" => {
                    for row in 0..frame.height() {
                        if matches!(column.get(row), Ok(AnyValue::Null)) {
                            rows.push(row);
                        }
                    }
                }
                "statistical" if column.dtype().is_numeric() => {
                    let values = (0..frame.height())
                        .filter_map(|row| {
                            column
                                .get(row)
                                .ok()
                                .and_then(value_as_f64)
                                .map(|v| (row, v))
                        })
                        .collect::<Vec<_>>();
                    if !values.is_empty() {
                        let mean = values.iter().map(|(_, v)| v).sum::<f64>() / values.len() as f64;
                        let variance = values.iter().map(|(_, v)| (v - mean).powi(2)).sum::<f64>()
                            / values.len() as f64;
                        let stddev = variance.sqrt();
                        if stddev > 0.0 {
                            rows.extend(
                                values
                                    .iter()
                                    .filter(|(_, v)| ((v - mean) / stddev).abs() > threshold)
                                    .map(|(row, _)| *row),
                            );
                        }
                    }
                }
                "pattern" if matches!(column.dtype(), DataType::String) => {
                    let lengths = (0..frame.height())
                        .filter_map(|row| match column.get(row) {
                            Ok(AnyValue::String(s)) => Some((row, s.chars().count())),
                            _ => None,
                        })
                        .collect::<Vec<_>>();
                    if !lengths.is_empty() {
                        let mut sorted_lengths = lengths
                            .iter()
                            .map(|(_, length)| *length)
                            .collect::<Vec<_>>();
                        let median_index = sorted_lengths.len() / 2;
                        sorted_lengths.select_nth_unstable(median_index);
                        let median = sorted_lengths[median_index].max(1);
                        rows.extend(lengths.iter().filter(|(row, n)| *n > median.saturating_mul(4).max(256) || matches!(column.get(*row), Ok(AnyValue::String(s)) if s.chars().any(char::is_control))).map(|(row, _)| *row));
                    }
                }
                _ => {}
            }
            method_cells += rows.len();
            method_rows.extend(rows.iter().copied());
            all_rows.extend(rows.iter().copied());
            let col_entry = by_column
                .entry(name.clone())
                .or_insert_with(|| json!({"anomaly_count": 0, "by_method": {}}));
            col_entry["anomaly_count"] =
                json!(col_entry["anomaly_count"].as_u64().unwrap_or(0) + rows.len() as u64);
            col_entry["by_method"][*method] = json!({"count": rows.len(), "rows": rows.iter().take(MAX_RETURNED_ROWS).copied().collect::<Vec<_>>()});
        }
        cell_count += method_cells;
        by_method.insert((*method).to_string(), json!({"anomaly_cells": method_cells, "affected_rows": method_rows.len(), "rows": method_rows.iter().copied().take(MAX_RETURNED_ROWS).collect::<Vec<_>>()}));
    }
    let denominator = frame
        .height()
        .saturating_mul(selected.len())
        .saturating_mul(methods.len());
    let score = if denominator == 0 {
        0.0
    } else {
        ratio(cell_count, denominator) * 100.0
    };
    Ok(json!({
        "anomalies": {"summary": {"affected_rows": all_rows.len(), "anomaly_cells": cell_count, "anomaly_score": score, "rows": all_rows.iter().copied().take(MAX_RETURNED_ROWS).collect::<Vec<_>>()}, "by_column": by_column, "by_method": by_method},
        "columns_analyzed": selected,
        "methods_used": methods,
        "sensitivity": sensitivity,
    }))
}

fn schema_error(column: &str, row: Option<usize>, rule: &str, message: &str) -> Value {
    let mut error = json!({"column": column, "rule": rule, "message": message});
    if let Some(row) = row {
        error["row"] = json!(row);
    }
    error
}

fn supported_type(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "int"
            | "integer"
            | "float"
            | "number"
            | "numeric"
            | "str"
            | "string"
            | "bool"
            | "boolean"
            | "datetime"
            | "date"
            | "category"
    )
}
fn type_matches(dtype: &DataType, expected: &str) -> bool {
    let expected = expected.to_ascii_lowercase();
    match expected.as_str() {
        "int" | "integer" => dtype.is_integer(),
        "float" | "number" | "numeric" => dtype.is_float() || dtype.is_integer(),
        "str" | "string" => matches!(dtype, DataType::String),
        "bool" | "boolean" => matches!(dtype, DataType::Boolean),
        "datetime" | "date" => matches!(dtype, DataType::Datetime(_, _) | DataType::Date),
        "category" => matches!(dtype, DataType::Categorical(_, _) | DataType::Enum(_, _)),
        _ => false,
    }
}
fn value_as_f64(value: AnyValue<'_>) -> Option<f64> {
    match value {
        AnyValue::UInt8(v) => Some(v as f64),
        AnyValue::UInt16(v) => Some(v as f64),
        AnyValue::UInt32(v) => Some(v as f64),
        AnyValue::UInt64(v) => Some(v as f64),
        AnyValue::Int8(v) => Some(v as f64),
        AnyValue::Int16(v) => Some(v as f64),
        AnyValue::Int32(v) => Some(v as f64),
        AnyValue::Int64(v) => Some(v as f64),
        AnyValue::Float32(v) if v.is_finite() => Some(v as f64),
        AnyValue::Float64(v) if v.is_finite() => Some(v),
        _ => None,
    }
}
fn ratio(numerator: usize, denominator: usize) -> f64 {
    if denominator == 0 {
        0.0
    } else {
        numerator as f64 / denominator as f64
    }
}
fn duplicate_row_count(frame: &DataFrame) -> usize {
    let mut seen = HashSet::new();
    let mut duplicates = 0;
    for row in 0..frame.height() {
        let encoded = frame
            .columns()
            .iter()
            .map(|c| c.get(row).map(any_to_json).unwrap_or(Value::Null))
            .collect::<Vec<_>>();
        if !seen.insert(serde_json::to_string(&encoded).unwrap_or_default()) {
            duplicates += 1;
        }
    }
    duplicates
}
fn numeric_outlier_count(frame: &DataFrame) -> usize {
    frame
        .columns()
        .iter()
        .filter(|c| c.dtype().is_numeric())
        .map(|column| {
            let mut values = (0..frame.height())
                .filter_map(|row| column.get(row).ok().and_then(value_as_f64))
                .collect::<Vec<_>>();
            if values.len() < 4 {
                return 0;
            }
            let q1_index = values.len() / 4;
            let q3_index = values.len() * 3 / 4;
            values.select_nth_unstable_by(q1_index, f64::total_cmp);
            let q1 = values[q1_index];
            values.select_nth_unstable_by(q3_index, f64::total_cmp);
            let q3 = values[q3_index];
            let spread = q3 - q1;
            values
                .iter()
                .filter(|v| **v < q1 - 1.5 * spread || **v > q3 + 1.5 * spread)
                .count()
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use polars::prelude::*;

    #[test]
    fn schema_reports_missing_columns_and_wrong_pattern_dtype() {
        let frame = df!("number" => [1i64, 2]).unwrap();
        let result = validate_schema(
            &frame,
            &json!({"number": {"pattern": "^[0-9]+$"}, "missing": {"type": "int"}}),
        )
        .unwrap();
        assert_eq!(result["is_valid"], false);
        let errors = result["validation_errors"].as_array().unwrap();
        assert!(errors.iter().any(|e| e["rule"] == "pattern"));
        assert!(errors.iter().any(|e| e["rule"] == "column"));
    }

    #[test]
    fn quality_rejects_unknown_rules_and_empty_frames_return_finite_score() {
        let empty = df!("a" => Vec::<i64>::new()).unwrap();
        assert!(check_data_quality(&empty, Some(&["typo".into()]))
            .unwrap_err()
            .starts_with("unsupported_quality_rule"));
        let result = check_data_quality(&empty, None).unwrap();
        assert!(result["quality_results"]["overall_score"]
            .as_f64()
            .unwrap()
            .is_finite());
        assert_eq!(result["quality_results"]["quality_level"], "No data");
    }

    #[test]
    fn anomaly_methods_validate_and_keep_original_row_addresses_with_nulls() {
        let mut values = vec![Some(1.0f64); 20];
        values[3] = None;
        values.push(Some(100.0));
        let frame = df!("x" => values).unwrap();
        assert!(find_anomalies(&frame, None, f64::NAN, None)
            .unwrap_err()
            .starts_with("invalid_sensitivity"));
        assert!(find_anomalies(&frame, None, 0.5, Some(&["typo".into()]))
            .unwrap_err()
            .starts_with("unsupported_anomaly_method"));
        let result = find_anomalies(&frame, None, 0.95, Some(&["statistical".into()])).unwrap();
        assert!(result["anomalies"]["by_method"]["statistical"]["rows"]
            .as_array()
            .unwrap()
            .contains(&json!(20)));
    }

    #[test]
    fn pattern_anomalies_keep_source_row_order_after_median_selection() {
        let values = vec![
            "a".to_string(),
            "b".to_string(),
            "c".to_string(),
            "d".to_string(),
            "x".repeat(257),
            "a\u{1}".to_string(),
        ];
        let frame = df!("text" => values).unwrap();
        let result = find_anomalies(&frame, None, 0.5, Some(&["pattern".into()])).unwrap();
        assert_eq!(
            result["anomalies"]["by_column"]["text"]["by_method"]["pattern"]["rows"],
            json!([4, 5])
        );
    }
}
