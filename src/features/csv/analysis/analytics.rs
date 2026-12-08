//! Read-only numeric and frequency analytics for CSV sessions.

use std::collections::HashMap;

use polars::prelude::{AnyValue, DataFrame};
use serde_json::{json, Map, Value};

use crate::features::csv::engine::transformations::any_to_json;

const MAX_SAMPLE_ROWS: usize = 1_000;

pub fn get_statistics(
    frame: &DataFrame,
    columns: Option<&[String]>,
    include_percentiles: bool,
) -> Result<Value, String> {
    let selected = if let Some(columns) = columns {
        select_columns(frame, Some(columns))?
    } else {
        frame
            .select(
                frame
                    .columns()
                    .iter()
                    .filter(|column| column.dtype().is_numeric())
                    .map(|column| column.name().as_str()),
            )
            .map_err(|error| format!("analytics_error: {error}"))?
    };
    let mut statistics = Map::new();
    for column in selected.columns() {
        let mut values = numeric_values(column, frame.height())?;
        let count = values.len();
        let mean = (count > 0).then(|| values.iter().sum::<f64>() / count as f64);
        let variance = mean.map(|mean| {
            values
                .iter()
                .map(|value| (value - mean).powi(2))
                .sum::<f64>()
                / count as f64
        });
        let min = values.iter().copied().min_by(f64::total_cmp);
        let max = values.iter().copied().max_by(f64::total_cmp);
        let mut result = json!({
            "count": count,
            "null_count": column.null_count(),
            "mean": mean,
            "std_dev": variance.map(f64::sqrt),
            "min": min,
            "max": max,
        });
        if include_percentiles {
            let mut sorted = std::mem::take(&mut values);
            sorted.sort_by(f64::total_cmp);
            result["percentiles"] = json!({
                "25": percentile(&sorted, 0.25),
                "50": percentile(&sorted, 0.50),
                "75": percentile(&sorted, 0.75),
            });
        }
        statistics.insert(column.name().to_string(), result);
    }
    Ok(json!({
        "statistics": statistics,
        "columns_analyzed": selected.get_column_names().iter().map(|n| n.to_string()).collect::<Vec<_>>(),
        "total_rows": frame.height(),
    }))
}

pub fn get_column_statistics(frame: &DataFrame, column: &str) -> Result<Value, String> {
    let result = get_statistics(frame, Some(&[column.to_string()]), true)?;
    Ok(json!({"statistics": result["statistics"][column]}))
}

pub fn get_correlation_matrix(
    frame: &DataFrame,
    method: &str,
    columns: Option<&[String]>,
    min_correlation: Option<f64>,
) -> Result<Value, String> {
    if !matches!(method, "pearson" | "spearman" | "kendall") {
        return Err(format!("unsupported_correlation_method: {method}"));
    }
    if min_correlation.is_some_and(|value| !value.is_finite() || !(0.0..=1.0).contains(&value)) {
        return Err("invalid_min_correlation: must be finite and between 0 and 1".into());
    }
    let selected = select_columns(frame, columns)?;
    let numeric = selected
        .columns()
        .iter()
        .filter(|column| column.dtype().is_numeric())
        .map(|column| column.name().to_string())
        .collect::<Vec<_>>();
    if let Some(requested) = columns {
        let non_numeric = requested
            .iter()
            .filter(|name| {
                selected
                    .column(name)
                    .is_ok_and(|column| !column.dtype().is_numeric())
            })
            .cloned()
            .collect::<Vec<_>>();
        if !non_numeric.is_empty() {
            return Err(format!("non_numeric_columns: {}", non_numeric.join(",")));
        }
    }
    let mut matrix = Map::new();
    let mut pairs = Vec::new();
    let values = numeric
        .iter()
        .map(|name| {
            let column = frame.column(name).expect("selected numeric column exists");
            column_values(column, frame.height())
        })
        .collect::<Result<Vec<_>, _>>()?;
    for (left_index, left) in numeric.iter().enumerate() {
        let mut row = Map::new();
        for (right_index, right) in numeric.iter().enumerate() {
            let correlation =
                correlation_values(&values[left_index], &values[right_index], method)?;
            row.insert(right.clone(), row_value(correlation));
            if left < right
                && correlation.is_some_and(|value| value.abs() >= min_correlation.unwrap_or(0.7))
            {
                pairs
                    .push(json!({"column_1": left, "column_2": right, "correlation": correlation}));
            }
        }
        matrix.insert(left.clone(), Value::Object(row));
    }
    pairs.sort_by(|a, b| {
        b["correlation"]
            .as_f64()
            .unwrap_or(0.0)
            .abs()
            .total_cmp(&a["correlation"].as_f64().unwrap_or(0.0).abs())
            .then_with(|| a["column_1"].as_str().cmp(&b["column_1"].as_str()))
    });
    Ok(json!({
        "method": method,
        "correlation_matrix": matrix,
        "high_correlations": pairs,
        "columns_analyzed": numeric,
    }))
}

pub fn get_value_counts(
    frame: &DataFrame,
    column: &str,
    normalize: bool,
    sort: bool,
    ascending: bool,
    top_n: Option<usize>,
) -> Result<Value, String> {
    if top_n == Some(0) {
        return Err("invalid_top_n: must be at least 1".into());
    }
    let values = frame
        .column(column)
        .map_err(|_| format!("column_not_found: {column}"))?;
    let mut seen = HashMap::<String, usize>::new();
    let mut entries = Vec::<(String, Value, usize)>::new();
    let mut null_count = 0usize;
    for row in 0..frame.height() {
        let value = values
            .get(row)
            .map_err(|e| format!("analytics_error: {e}"))?;
        if matches!(value, AnyValue::Null) {
            null_count += 1;
        }
        let value = any_to_json(value);
        let key = serde_json::to_string(&value).unwrap_or_else(|_| value.to_string());
        if let Some(index) = seen.get(&key).copied() {
            entries[index].2 += 1;
        } else {
            seen.insert(key.clone(), entries.len());
            entries.push((key, value, 1));
        }
    }
    let unique_values = entries.len();
    let total_count = frame.height();
    let compare_entries =
        |(left_key, _, left): &(String, Value, usize),
         (right_key, _, right): &(String, Value, usize)| {
            let count_order = left.cmp(right);
            let count_order = if ascending {
                count_order
            } else {
                count_order.reverse()
            };
            count_order.then_with(|| left_key.cmp(right_key))
        };
    if sort {
        if let Some(limit) = top_n.map(|limit| limit.min(1_000)) {
            if entries.len() > limit {
                entries.select_nth_unstable_by(limit, compare_entries);
                entries.truncate(limit);
            }
        }
        entries.sort_by(compare_entries);
    } else if let Some(limit) = top_n {
        entries.truncate(limit.min(1_000));
    }
    let counts = entries.iter().map(|(_, value, count)| json!({
        "value": value,
        "count": count,
        "frequency": if normalize && total_count > 0 { Some(*count as f64 / total_count as f64) } else { None },
        "is_null": value.is_null(),
    })).collect::<Vec<_>>();
    Ok(json!({
        "column": column,
        "value_counts": counts,
        "unique_values": unique_values,
        "null_count": null_count,
        "total_count": total_count,
        "normalized": normalize,
    }))
}

pub fn detect_outliers(
    frame: &DataFrame,
    columns: Option<&[String]>,
    method: &str,
    threshold: f64,
) -> Result<Value, String> {
    if !matches!(method, "iqr" | "zscore") {
        return Err(format!("unsupported_outlier_method: {method}"));
    }
    if !threshold.is_finite() || threshold <= 0.0 {
        return Err("invalid_threshold: must be finite and greater than 0".into());
    }
    let selected = select_columns(frame, columns)?;
    let mut outliers = Map::new();
    let mut total = 0usize;
    let mut analyzed = Vec::new();
    for column in selected
        .columns()
        .iter()
        .filter(|column| column.dtype().is_numeric())
    {
        analyzed.push(column.name().to_string());
        let values = numeric_values_with_rows(column, frame.height())?;
        let mean = if values.is_empty() {
            0.0
        } else {
            values.iter().map(|(_, value)| *value).sum::<f64>() / values.len() as f64
        };
        let stddev = if values.is_empty() {
            0.0
        } else {
            (values
                .iter()
                .map(|(_, value)| (value - mean).powi(2))
                .sum::<f64>()
                / values.len() as f64)
                .sqrt()
        };
        let (lower, upper) = if method == "iqr" && values.len() >= 4 {
            let mut sorted = values.iter().map(|(_, value)| *value).collect::<Vec<_>>();
            sorted.sort_by(f64::total_cmp);
            let q1 = percentile(&sorted, 0.25).unwrap();
            let q3 = percentile(&sorted, 0.75).unwrap();
            let spread = q3 - q1;
            (Some(q1 - threshold * spread), Some(q3 + threshold * spread))
        } else {
            (None, None)
        };
        let mut found_count = 0;
        let mut samples = Vec::with_capacity(MAX_SAMPLE_ROWS.min(values.len()));
        for &(row, value) in &values {
            let is_outlier = if method == "zscore" {
                stddev > 0.0 && ((value - mean) / stddev).abs() > threshold
            } else if let (Some(lower), Some(upper)) = (lower, upper) {
                value < lower || value > upper
            } else {
                false
            };
            if is_outlier {
                found_count += 1;
                if samples.len() < MAX_SAMPLE_ROWS {
                    samples.push(json!({"row": row, "value": value}));
                }
            }
        }
        total += found_count;
        outliers.insert(
            column.name().to_string(),
            json!({"count": found_count, "rows": samples}),
        );
    }
    Ok(
        json!({"method": method, "threshold": threshold, "outliers": outliers, "total_outliers": total, "columns_analyzed": analyzed}),
    )
}

fn select_columns(frame: &DataFrame, columns: Option<&[String]>) -> Result<DataFrame, String> {
    let Some(columns) = columns else {
        return Ok(frame.clone());
    };
    if columns.is_empty() {
        return Err("invalid_columns: provide at least one column".into());
    }
    let mut seen = std::collections::HashSet::new();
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
        .map_err(|e| format!("analytics_error: {e}"))
}

fn numeric_values(column: &polars::prelude::Column, rows: usize) -> Result<Vec<f64>, String> {
    if !column.dtype().is_numeric() {
        return Err(format!("non_numeric_column: {}", column.name()));
    }
    let mut values = Vec::new();
    for row in 0..rows {
        match column
            .get(row)
            .map_err(|error| format!("analytics_error: {error}"))?
        {
            AnyValue::Null => {}
            value => {
                let number = to_f64(value).ok_or_else(|| {
                    format!(
                        "analytics_error: non-numeric value in {} row {row}",
                        column.name()
                    )
                })?;
                if number.is_finite() {
                    values.push(number);
                }
            }
        }
    }
    Ok(values)
}

fn numeric_values_with_rows(
    column: &polars::prelude::Column,
    rows: usize,
) -> Result<Vec<(usize, f64)>, String> {
    if !column.dtype().is_numeric() {
        return Err(format!("non_numeric_column: {}", column.name()));
    }
    let mut values = Vec::new();
    for row in 0..rows {
        match column
            .get(row)
            .map_err(|error| format!("analytics_error: {error}"))?
        {
            AnyValue::Null => {}
            value => {
                let number = to_f64(value).ok_or_else(|| {
                    format!(
                        "analytics_error: non-numeric value in {} row {row}",
                        column.name()
                    )
                })?;
                if number.is_finite() {
                    values.push((row, number));
                }
            }
        }
    }
    Ok(values)
}

fn to_f64(value: AnyValue<'_>) -> Option<f64> {
    match value {
        AnyValue::UInt8(v) => Some(v as f64),
        AnyValue::UInt16(v) => Some(v as f64),
        AnyValue::UInt32(v) => Some(v as f64),
        AnyValue::UInt64(v) => Some(v as f64),
        AnyValue::Int8(v) => Some(v as f64),
        AnyValue::Int16(v) => Some(v as f64),
        AnyValue::Int32(v) => Some(v as f64),
        AnyValue::Int64(v) => Some(v as f64),
        AnyValue::Float32(v) => Some(v as f64),
        AnyValue::Float64(v) => Some(v),
        _ => None,
    }
}

fn percentile(sorted: &[f64], p: f64) -> Option<f64> {
    if sorted.is_empty() {
        return None;
    }
    let position = p.clamp(0.0, 1.0) * (sorted.len() - 1) as f64;
    let lower = position.floor() as usize;
    let upper = position.ceil() as usize;
    let fraction = position - lower as f64;
    Some(sorted[lower] * (1.0 - fraction) + sorted[upper] * fraction)
}

fn row_value(value: Option<f64>) -> Value {
    value.map(|value| json!(value)).unwrap_or(Value::Null)
}

fn column_values(
    column: &polars::prelude::Column,
    rows: usize,
) -> Result<Vec<Option<f64>>, String> {
    (0..rows)
        .map(|row| match column.get(row) {
            Ok(AnyValue::Null) => Ok(None),
            Ok(value) => Ok(to_f64(value).filter(|value| value.is_finite())),
            Err(error) => Err(format!("analytics_error: {error}")),
        })
        .collect()
}

fn correlation_values(
    left: &[Option<f64>],
    right: &[Option<f64>],
    method: &str,
) -> Result<Option<f64>, String> {
    if method == "pearson" {
        return Ok(pearson_pairwise(left, right));
    }
    let pairs = left
        .iter()
        .zip(right)
        .filter_map(|(left, right)| left.zip(*right))
        .collect::<Vec<_>>();
    if pairs.len() < 2 {
        return Ok(None);
    }
    if method == "kendall" {
        return Ok(kendall_tau_b(pairs));
    }
    let (mut xs, mut ys): (Vec<f64>, Vec<f64>) = pairs.into_iter().unzip();
    if method == "spearman" {
        xs = ranks(&xs);
        ys = ranks(&ys);
    }
    Ok(pearson_values(&xs, &ys))
}

fn pearson_pairwise(left: &[Option<f64>], right: &[Option<f64>]) -> Option<f64> {
    let mut count = 0usize;
    let (mut sum_x, mut sum_y) = (0.0, 0.0);
    for (left, right) in left.iter().zip(right) {
        if let Some((x, y)) = left.zip(*right) {
            count += 1;
            sum_x += x;
            sum_y += y;
        }
    }
    if count < 2 {
        return None;
    }
    let mean_x = sum_x / count as f64;
    let mean_y = sum_y / count as f64;
    let (mut covariance, mut var_x, mut var_y) = (0.0, 0.0, 0.0);
    for (left, right) in left.iter().zip(right) {
        if let Some((x, y)) = left.zip(*right) {
            covariance += (x - mean_x) * (y - mean_y);
            var_x += (x - mean_x).powi(2);
            var_y += (y - mean_y).powi(2);
        }
    }
    if var_x == 0.0 || var_y == 0.0 {
        None
    } else {
        Some((covariance / (var_x * var_y).sqrt()).clamp(-1.0, 1.0))
    }
}

fn pearson_values(xs: &[f64], ys: &[f64]) -> Option<f64> {
    if xs.len() < 2 {
        return None;
    }
    let mean_x = xs.iter().sum::<f64>() / xs.len() as f64;
    let mean_y = ys.iter().sum::<f64>() / ys.len() as f64;
    let covariance = xs
        .iter()
        .zip(ys)
        .map(|(x, y)| (x - mean_x) * (y - mean_y))
        .sum::<f64>();
    let var_x = xs.iter().map(|x| (x - mean_x).powi(2)).sum::<f64>();
    let var_y = ys.iter().map(|y| (y - mean_y).powi(2)).sum::<f64>();
    if var_x == 0.0 || var_y == 0.0 {
        None
    } else {
        Some((covariance / (var_x * var_y).sqrt()).clamp(-1.0, 1.0))
    }
}

fn ranks(values: &[f64]) -> Vec<f64> {
    let mut order = (0..values.len()).collect::<Vec<_>>();
    order.sort_by(|a, b| values[*a].total_cmp(&values[*b]));
    let mut result = vec![0.0; values.len()];
    let mut start = 0;
    while start < order.len() {
        let mut end = start + 1;
        while end < order.len() && values[order[start]] == values[order[end]] {
            end += 1;
        }
        let rank = (start + 1 + end) as f64 / 2.0;
        for index in &order[start..end] {
            result[*index] = rank;
        }
        start = end;
    }
    result
}

fn kendall_tau_b(mut pairs: Vec<(f64, f64)>) -> Option<f64> {
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
    let n = pairs.len() as u128;
    let all_pairs = n * n.saturating_sub(1) / 2;

    let mut ties_x = 0u128;
    let mut ties_both = 0u128;
    let mut start = 0;
    while start < pairs.len() {
        let mut end = start + 1;
        while end < pairs.len() && pairs[start].0.total_cmp(&pairs[end].0).is_eq() {
            end += 1;
        }
        ties_x += choose_two((end - start) as u128);
        let mut tie_start = start;
        while tie_start < end {
            let mut tie_end = tie_start + 1;
            while tie_end < end && pairs[tie_start].1.total_cmp(&pairs[tie_end].1).is_eq() {
                tie_end += 1;
            }
            ties_both += choose_two((tie_end - tie_start) as u128);
            tie_start = tie_end;
        }
        start = end;
    }

    let mut sorted_y = pairs.iter().map(|(_, y)| *y).collect::<Vec<_>>();
    sorted_y.sort_by(f64::total_cmp);
    let mut ties_y = 0u128;
    let mut y_start = 0;
    while y_start < sorted_y.len() {
        let mut y_end = y_start + 1;
        while y_end < sorted_y.len() && sorted_y[y_start].total_cmp(&sorted_y[y_end]).is_eq() {
            y_end += 1;
        }
        ties_y += choose_two((y_end - y_start) as u128);
        y_start = y_end;
    }
    sorted_y.dedup_by(|a, b| a.total_cmp(b).is_eq());

    let mut fenwick = vec![0usize; sorted_y.len() + 1];
    let mut inserted = 0usize;
    let mut discordant = 0u128;
    start = 0;
    while start < pairs.len() {
        let mut end = start + 1;
        while end < pairs.len() && pairs[start].0.total_cmp(&pairs[end].0).is_eq() {
            end += 1;
        }
        for (_, y) in &pairs[start..end] {
            let rank = sorted_y
                .binary_search_by(|candidate| candidate.total_cmp(y))
                .expect("y value was included in coordinate compression");
            let mut index = rank + 1;
            let mut less_or_equal = 0usize;
            while index > 0 {
                less_or_equal += fenwick[index];
                index &= index - 1;
            }
            discordant += (inserted - less_or_equal) as u128;
        }
        for (_, y) in &pairs[start..end] {
            let rank = sorted_y
                .binary_search_by(|candidate| candidate.total_cmp(y))
                .expect("y value was included in coordinate compression");
            let mut index = rank + 1;
            while index < fenwick.len() {
                fenwick[index] += 1;
                index += index & index.wrapping_neg();
            }
            inserted += 1;
        }
        start = end;
    }

    let comparable_pairs = all_pairs - ties_x - ties_y + ties_both;
    let numerator = comparable_pairs as f64 - 2.0 * discordant as f64;
    let denominator = ((all_pairs - ties_x) as f64 * (all_pairs - ties_y) as f64).sqrt();
    (denominator > 0.0).then_some((numerator / denominator).clamp(-1.0, 1.0))
}

fn choose_two(value: u128) -> u128 {
    value * value.saturating_sub(1) / 2
}

#[cfg(test)]
mod tests {
    use super::*;
    use polars::prelude::*;

    #[test]
    fn stats_correlation_and_outliers_report_numeric_values() {
        let frame =
            df!("x" => [1.0, 2.0, 3.0, 4.0, 100.0], "y" => [2.0, 4.0, 6.0, 8.0, 200.0]).unwrap();
        assert_eq!(
            get_statistics(&frame, None, true).unwrap()["statistics"]["x"]["count"],
            5
        );
        assert_eq!(
            get_correlation_matrix(&frame, "pearson", None, Some(0.9)).unwrap()
                ["correlation_matrix"]["x"]["y"],
            1.0
        );
        assert!(
            detect_outliers(&frame, None, "iqr", 1.5).unwrap()["total_outliers"]
                .as_u64()
                .unwrap()
                > 0
        );
    }

    #[test]
    fn statistics_default_to_numeric_columns_and_reject_explicit_text_columns() {
        let frame = df!("x" => [1i64, 2], "label" => ["a", "b"]).unwrap();
        assert_eq!(
            get_statistics(&frame, None, false).unwrap()["columns_analyzed"],
            json!(["x"])
        );
        assert!(get_column_statistics(&frame, "label")
            .unwrap_err()
            .starts_with("non_numeric_column"));
    }

    #[test]
    fn value_counts_keep_null_distinct_from_string_nan() {
        let frame = df!("v" => [Some("NaN"), None, Some("x")]).unwrap();
        let result = get_value_counts(&frame, "v", true, true, false, None).unwrap();
        let counts = result["value_counts"].as_array().unwrap();
        assert_eq!(counts.len(), 3);
        assert!(counts
            .iter()
            .any(|entry| entry["value"] == "NaN" && entry["is_null"] == false));
        assert!(counts
            .iter()
            .any(|entry| entry["value"].is_null() && entry["is_null"] == true));
    }

    #[test]
    fn value_counts_top_n_keeps_sorted_prefix_and_full_totals() {
        let frame = df!("v" => ["b", "a", "c", "b", "a", "b", "d", "d", "d", "c"]).unwrap();

        let top = get_value_counts(&frame, "v", false, true, false, Some(2)).unwrap();
        assert_eq!(top["unique_values"], 4);
        assert_eq!(top["value_counts"][0]["value"], "b");
        assert_eq!(top["value_counts"][0]["count"], 3);
        assert_eq!(top["value_counts"][1]["value"], "d");
        assert_eq!(top["value_counts"][1]["count"], 3);

        let ascending = get_value_counts(&frame, "v", false, true, true, Some(2)).unwrap();
        assert_eq!(ascending["value_counts"][0]["value"], "a");
        assert_eq!(ascending["value_counts"][0]["count"], 2);
        assert_eq!(ascending["value_counts"][1]["value"], "c");
    }

    #[test]
    fn rank_correlations_handle_ties_and_invalid_methods() {
        let frame = df!("x" => [1, 1, 2, 3], "y" => [2, 2, 4, 6]).unwrap();
        for method in ["spearman", "kendall"] {
            assert_eq!(
                get_correlation_matrix(&frame, method, None, None).unwrap()["correlation_matrix"]
                    ["x"]["y"],
                1.0
            );
        }
        assert!(get_correlation_matrix(&frame, "bad", None, None)
            .unwrap_err()
            .starts_with("unsupported_correlation_method"));
    }

    #[test]
    fn kendall_handles_pairwise_nulls_and_non_perfect_ties() {
        let descending = df!(
            "x" => [Some(1i64), Some(2), None, Some(4)],
            "y" => [Some(4i64), Some(3), Some(2), Some(1)]
        )
        .unwrap();
        assert_eq!(
            get_correlation_matrix(&descending, "kendall", None, None).unwrap()
                ["correlation_matrix"]["x"]["y"],
            -1.0
        );

        let tied = df!("x" => [1, 1, 2, 2], "y" => [1, 2, 1, 2]).unwrap();
        assert_eq!(
            get_correlation_matrix(&tied, "kendall", None, None).unwrap()["correlation_matrix"]
                ["x"]["y"],
            0.0
        );
    }
}
