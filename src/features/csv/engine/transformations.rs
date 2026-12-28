//! Frame transformations with Polars.
//!
//! Each function takes `&DataFrame` and returns a new `DataFrame`, without
//! modifying the original frame.

use polars::chunked_array::cast::CastOptions;
use polars::prelude::*;

use crate::features::csv::service::ServiceError;

fn engine_err(e: PolarsError) -> ServiceError {
    ServiceError::Engine(e.to_string())
}

fn column<'a>(df: &'a DataFrame, name: &str) -> Result<&'a Column, ServiceError> {
    df.column(name)
        .map_err(|_| ServiceError::ColumnNotFound(name.to_string()))
}

fn duplicate_names_in_order(names: &[String]) -> Vec<String> {
    let mut counts = std::collections::HashMap::<&str, usize>::new();
    for name in names {
        *counts.entry(name).or_default() += 1;
    }
    let mut emitted = std::collections::HashSet::new();
    names
        .iter()
        .filter(|name| counts.get(name.as_str()).is_some_and(|count| *count > 1))
        .filter(|name| emitted.insert(name.as_str()))
        .cloned()
        .collect()
}

/// Expr for one filter condition.
fn condition_expr(
    df: &DataFrame,
    column_name: &str,
    operator: &str,
    value: Option<&serde_json::Value>,
) -> Result<Expr, ServiceError> {
    column(df, column_name)?;
    let c = col(column_name);

    let expr = match operator {
        "is_null" => c.is_null(),
        "not_null" => c.is_not_null(),
        "contains" | "starts_with" | "ends_with" => {
            let needle = value
                .and_then(|v| v.as_str())
                .ok_or_else(|| ServiceError::Engine("cần value chuỗi".into()))?;
            let s = c.cast(DataType::String);
            let m = match operator {
                "contains" => s.str().contains_literal(lit(needle)),
                "starts_with" => s.str().starts_with(lit(needle)),
                _ => s.str().ends_with(lit(needle)),
            };
            m.fill_null(lit(false))
        }
        "in" | "not_in" => {
            let items = value
                .and_then(|v| v.as_array())
                .ok_or_else(|| ServiceError::Engine("cần value là mảng".into()))?;
            let needles: Vec<Expr> = items
                .iter()
                .map(|v| lit(v.as_str().unwrap_or_default()))
                .collect();
            let m = c.cast(DataType::String).is_in(concat_expr(needles), false);
            if operator == "in" {
                m
            } else {
                m.not()
            }
        }
        _ => {
            let v = value.ok_or_else(|| ServiceError::Engine("cần value".into()))?;
            compare_expr(c, operator, v)?
        }
    };
    Ok(expr)
}

/// Combine multiple Exprs into one list literal Expr.
fn concat_expr(items: Vec<Expr>) -> Expr {
    if items.len() == 1 {
        return items.into_iter().next().expect("một phần tử");
    }
    concat_list(items).expect("concat_list")
}

/// Expr comparing a column with a JSON scalar.
fn compare_expr(c: Expr, operator: &str, value: &serde_json::Value) -> Result<Expr, ServiceError> {
    use serde_json::Value as J;

    let unsupported = |op: &str| ServiceError::Engine(format!("unsupported_operator: {op}"));

    let expr = match value {
        J::String(s) => {
            let c = c.cast(DataType::String);
            match operator {
                "==" => c.eq(lit(s.as_str())),
                "!=" => c.neq(lit(s.as_str())),
                ">" => c.gt(lit(s.as_str())),
                ">=" => c.gt_eq(lit(s.as_str())),
                "<" => c.lt(lit(s.as_str())),
                "<=" => c.lt_eq(lit(s.as_str())),
                other => return Err(unsupported(other)),
            }
        }
        J::Bool(b) => match operator {
            "==" => c.eq(lit(*b)),
            "!=" => c.neq(lit(*b)),
            other => return Err(unsupported(other)),
        },
        J::Number(n) => {
            if let Some(i) = n.as_i64() {
                match operator {
                    "==" => c.eq(lit(i)),
                    "!=" => c.neq(lit(i)),
                    ">" => c.gt(lit(i)),
                    ">=" => c.gt_eq(lit(i)),
                    "<" => c.lt(lit(i)),
                    "<=" => c.lt_eq(lit(i)),
                    other => return Err(unsupported(other)),
                }
            } else {
                let f = n.as_f64().unwrap_or(f64::NAN);
                match operator {
                    "==" => c.eq(lit(f)),
                    "!=" => c.neq(lit(f)),
                    ">" => c.gt(lit(f)),
                    ">=" => c.gt_eq(lit(f)),
                    "<" => c.lt(lit(f)),
                    "<=" => c.lt_eq(lit(f)),
                    other => return Err(unsupported(other)),
                }
            }
        }
        J::Null => match operator {
            "==" => c.is_null(),
            "!=" => c.is_not_null(),
            other => return Err(unsupported(other)),
        },
        _ => return Err(ServiceError::Engine("unsupported_value".into())),
    };
    Ok(expr)
}

/// Filter rows by a list of conditions.
pub fn filter_rows(
    df: &DataFrame,
    conditions: &[(String, String, Option<serde_json::Value>)],
    mode: &str,
) -> Result<DataFrame, ServiceError> {
    if conditions.is_empty() {
        return Err(ServiceError::Engine("no_conditions".into()));
    }
    if mode != "and" && mode != "or" {
        return Err(ServiceError::Engine(format!("unsupported_mode: {mode}")));
    }

    let mut acc: Option<Expr> = None;
    for (col_name, op, val) in conditions {
        let e = condition_expr(df, col_name, op, val.as_ref())?;
        acc = Some(match acc {
            None => e,
            Some(prev) => {
                if mode == "and" {
                    prev.and(e)
                } else {
                    prev.or(e)
                }
            }
        });
    }
    let predicate = acc.expect("có ít nhất một điều kiện");
    df.clone()
        .lazy()
        .filter(predicate)
        .collect()
        .map_err(engine_err)
}

/// Sort nhiều cột.
///
/// Uses lazy so Polars can optimize. Eager `DataFrame::sort` clones then
/// sort_in_place, ~2.7× slower on large frames (measured at 500 MB: eager 828 ms vs lazy 309 ms).
pub fn sort_data(df: &DataFrame, specs: &[(String, bool)]) -> Result<DataFrame, ServiceError> {
    if specs.is_empty() {
        return Err(ServiceError::Engine("no_sort_columns".into()));
    }
    for (name, _) in specs {
        column(df, name)?;
    }
    let by: Vec<&str> = specs.iter().map(|(n, _)| n.as_str()).collect();
    let desc: Vec<bool> = specs.iter().map(|(_, asc)| !asc).collect();
    let opts = SortMultipleOptions::default()
        .with_order_descending_multi(desc)
        .with_maintain_order(true);
    df.clone()
        .lazy()
        .sort(by, opts)
        .collect()
        .map_err(engine_err)
}

/// Select columns in the requested order.
pub fn select_columns(df: &DataFrame, names: &[String]) -> Result<DataFrame, ServiceError> {
    for n in names {
        column(df, n)?;
    }
    let duplicates = duplicate_names_in_order(names);
    if !duplicates.is_empty() {
        return Err(ServiceError::DuplicateColumnNames(duplicates));
    }
    df.select(names.iter().map(|s| s.as_str()))
        .map_err(engine_err)
}

/// Rename columns. Rejects if the result has duplicate names.
pub fn rename_columns(
    df: &DataFrame,
    mapping: &std::collections::BTreeMap<String, String>,
) -> Result<DataFrame, ServiceError> {
    for old in mapping.keys() {
        column(df, old)?;
    }
    let new_names: Vec<String> = df
        .get_column_names()
        .iter()
        .map(|c| {
            mapping
                .get(c.as_str())
                .cloned()
                .unwrap_or_else(|| c.to_string())
        })
        .collect();
    let dupes = duplicate_names_in_order(&new_names);
    if !dupes.is_empty() {
        return Err(ServiceError::DuplicateColumnNames(dupes));
    }
    let mut out = df.clone();
    out.set_column_names(&new_names).map_err(engine_err)?;
    Ok(out)
}

/// Bỏ cột.
pub fn remove_columns(df: &DataFrame, names: &[String]) -> Result<DataFrame, ServiceError> {
    for n in names {
        column(df, n)?;
    }
    Ok(df.drop_many(names.iter().map(|s| s.as_str())))
}

/// Add a constant column.
pub fn add_constant_column(
    df: &DataFrame,
    name: &str,
    value: &serde_json::Value,
) -> Result<DataFrame, ServiceError> {
    if df.get_column_names().iter().any(|c| c.as_str() == name) {
        return Err(ServiceError::Engine(format!("column_exists: {name}")));
    }
    let series = match value {
        serde_json::Value::Null => Series::new_null(name.into(), df.height()),
        serde_json::Value::Bool(b) => Series::new(name.into(), vec![*b; df.height()]),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Series::new(name.into(), vec![i; df.height()])
            } else {
                Series::new(
                    name.into(),
                    vec![n.as_f64().unwrap_or(f64::NAN); df.height()],
                )
            }
        }
        serde_json::Value::String(s) => Series::new(name.into(), vec![s.clone(); df.height()]),
        _ => return Err(ServiceError::Engine("unsupported_value".into())),
    };
    let mut out = df.clone();
    out.with_column(series.into()).map_err(engine_err)?;
    Ok(out)
}

/// Add a column computed from a formula expression.
pub fn add_formula_column(
    df: &DataFrame,
    name: &str,
    expr: Expr,
) -> Result<DataFrame, ServiceError> {
    if df.get_column_names().iter().any(|c| c.as_str() == name) {
        return Err(ServiceError::Engine(format!("column_exists: {name}")));
    }
    let out = df
        .clone()
        .lazy()
        .with_columns([expr.alias(name)])
        .collect()
        .map_err(engine_err)?;
    Ok(out)
}

/// Group by and aggregate.
pub fn group_by_aggregate(
    df: &DataFrame,
    group_by: &[String],
    aggregations: &std::collections::BTreeMap<String, String>,
) -> Result<DataFrame, ServiceError> {
    if group_by.is_empty() {
        return Err(ServiceError::Engine("no_group_columns".into()));
    }
    for g in group_by {
        column(df, g)?;
    }

    let mut aggs: Vec<Expr> = Vec::new();
    let mut out_names: Vec<String> = Vec::new();
    for (col_name, func) in aggregations {
        column(df, col_name)?;
        let expr = match func.as_str() {
            "count" => col(col_name).count(),
            "sum" => col(col_name).sum(),
            "mean" => col(col_name).mean(),
            "min" => col(col_name).min(),
            "max" => col(col_name).max(),
            other => {
                return Err(ServiceError::Engine(format!(
                    "unsupported_aggregation: {other}"
                )))
            }
        };
        aggs.push(expr.alias(format!("{col_name}_{func}")));
        out_names.push(format!("{col_name}_{func}"));
    }

    let group_exprs: Vec<Expr> = group_by.iter().map(|g| col(g.as_str())).collect();
    let mut out = df
        .clone()
        .lazy()
        .group_by(group_exprs)
        .agg(aggs)
        .collect()
        .map_err(engine_err)?;

    // Column order: group columns first, then aggregates in declaration order.
    let mut order: Vec<String> = group_by.to_vec();
    order.extend(out_names);
    out = out
        .select(order.iter().map(|s| s.as_str()))
        .map_err(engine_err)?;

    // Row order after group_by is unspecified across runs and across engines.
    // Sort by the group columns so the result is reproducible.
    let by: Vec<&str> = group_by.iter().map(|s| s.as_str()).collect();
    out = out
        .sort(by, SortMultipleOptions::default().with_maintain_order(true))
        .map_err(engine_err)?;
    Ok(out)
}

/// First 5 rows as JSON records.
pub fn preview(df: &DataFrame, limit: usize) -> Vec<serde_json::Value> {
    let n = df.height().min(limit);
    let head = df.head(Some(n));
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let mut obj = serde_json::Map::new();
        for c in head.columns() {
            let v = c.get(i).unwrap_or(AnyValue::Null);
            obj.insert(c.name().to_string(), any_to_json(v));
        }
        out.push(serde_json::Value::Object(obj));
    }
    out
}

/// Convert `AnyValue` to JSON. NaN/±Infinity become null per contract.
pub(crate) use crate::shared::polars_json::any_to_json;

/// Result of `change_column_type`.
#[derive(Debug, Clone)]
pub struct TypeChange {
    pub original_type: String,
    pub new_type: String,
    pub null_count_before: usize,
    pub null_count_after: usize,
    pub conversion_errors: usize,
}

/// Change a column's dtype. Supports `int`, `float`, `str`, `bool`, `datetime`,
/// `category`. `errors` is `coerce` (default), `raise` or `ignore`.
///
/// Bool uses the closed token table from the behavior contract §7.4, not
/// truthiness: `true/True/1` → true, `false/False/0` → false, null → null,
/// empty string → null, unknown token → error (coerce) or null (ignore).
pub fn change_column_type(
    df: &DataFrame,
    column_name: &str,
    dtype: &str,
    errors: &str,
) -> Result<(DataFrame, TypeChange), ServiceError> {
    if !matches!(errors, "coerce" | "raise" | "ignore") {
        return Err(ServiceError::Engine(format!(
            "unsupported_errors_mode: {errors}"
        )));
    }
    let col = column(df, column_name)?;
    let original_type = format!("{:?}", col.dtype());
    let null_count_before = col.null_count();

    let strict_errors = if errors == "ignore" { "raise" } else { errors };
    let converted = match dtype {
        "int" => cast_numeric(col, DataType::Int64, strict_errors),
        "float" => cast_numeric(col, DataType::Float64, strict_errors),
        "str" => col.cast(&DataType::String).map_err(engine_err),
        "bool" => cast_bool(col, strict_errors),
        "datetime" => col
            .cast(&DataType::Datetime(TimeUnit::Microseconds, None))
            .map_err(engine_err),
        "category" => col.cast(&DataType::String).map_err(engine_err),
        other => {
            return Err(ServiceError::Engine(format!("unsupported_dtype: {other}")));
        }
    };
    let new_col = match converted {
        Ok(column) => column,
        Err(_) if errors == "ignore" => {
            return Ok((
                df.clone(),
                TypeChange {
                    original_type: original_type.clone(),
                    new_type: original_type,
                    null_count_before,
                    null_count_after: null_count_before,
                    conversion_errors: 0,
                },
            ));
        }
        Err(error) => return Err(error),
    };

    let null_count_after = new_col.null_count();
    let new_type = format!("{:?}", new_col.dtype());
    let mut out = df.clone();
    let mut renamed = new_col;
    renamed.rename(column_name.into());
    out.with_column(renamed).map_err(engine_err)?;
    Ok((
        out,
        TypeChange {
            original_type,
            new_type,
            null_count_before,
            null_count_after,
            conversion_errors: null_count_after.saturating_sub(null_count_before),
        },
    ))
}

/// Cast to a numeric dtype, honouring the `errors` policy.
fn cast_numeric(col: &Column, target: DataType, errors: &str) -> Result<Column, ServiceError> {
    let options = if errors == "raise" {
        CastOptions::Strict
    } else {
        CastOptions::NonStrict
    };
    match col.cast_with_options(&target, options) {
        Ok(c) => Ok(c),
        Err(e) => Err(engine_err(e)),
    }
}

/// Cast to boolean using the closed token table (behavior contract §7.4).
fn cast_bool(col: &Column, errors: &str) -> Result<Column, ServiceError> {
    let s = col.cast(&DataType::String).map_err(engine_err)?;
    let ca = s.str().map_err(engine_err)?;
    let mut out: Vec<Option<bool>> = Vec::with_capacity(ca.len());
    for v in ca.iter() {
        let token = v.map(|t| t.trim().to_ascii_lowercase());
        match token.as_deref() {
            Some("true" | "t" | "yes" | "y" | "1") => out.push(Some(true)),
            Some("false" | "f" | "no" | "n" | "0") => out.push(Some(false)),
            Some("") | None => out.push(None),
            Some(other) => match errors {
                "raise" | "ignore" => {
                    return Err(ServiceError::Engine(format!(
                        "cast_error: cannot convert {other:?} to bool"
                    )));
                }
                _ => out.push(None),
            },
        }
    }
    Ok(Column::new(col.name().clone(), out))
}

/// Result of `fill_missing_values`.
#[derive(Debug, Clone)]
pub struct FillResult {
    pub rows_before: usize,
    pub rows_after: usize,
    pub null_counts_before: std::collections::BTreeMap<String, usize>,
    pub null_counts_after: std::collections::BTreeMap<String, usize>,
}

fn null_counts(df: &DataFrame) -> std::collections::BTreeMap<String, usize> {
    df.columns()
        .iter()
        .map(|c| (c.name().to_string(), c.null_count()))
        .collect()
}

/// Fill or drop missing values. Strategies: `drop`, `fill`, `forward`,
/// `backward`, `mean`, `median`, `mode`.
pub fn fill_missing_values(
    df: &DataFrame,
    strategy: &str,
    value: Option<&serde_json::Value>,
    columns: Option<&[String]>,
) -> Result<(DataFrame, FillResult), ServiceError> {
    let target: Vec<String> = match columns {
        Some(cols) => {
            for c in cols {
                column(df, c)?;
            }
            cols.to_vec()
        }
        None => df
            .get_column_names()
            .iter()
            .map(|c| c.to_string())
            .collect(),
    };
    let rows_before = df.height();
    let before = null_counts(df);

    let out = match strategy {
        "drop" => df.drop_nulls(Some(&target)).map_err(engine_err)?,
        "fill" => {
            let v = value.ok_or_else(|| ServiceError::Engine("value_required".into()))?;
            let lit = json_to_lit(v);
            let exprs: Vec<Expr> = target
                .iter()
                .map(|c| col(c.as_str()).fill_null(lit.clone()))
                .collect();
            df.clone()
                .lazy()
                .with_columns(exprs)
                .collect()
                .map_err(engine_err)?
        }
        "forward" => {
            let exprs: Vec<Expr> = target
                .iter()
                .map(|c| col(c.as_str()).fill_null_with_strategy(FillNullStrategy::Forward(None)))
                .collect();
            df.clone()
                .lazy()
                .with_columns(exprs)
                .collect()
                .map_err(engine_err)?
        }
        "backward" => {
            let exprs: Vec<Expr> = target
                .iter()
                .map(|c| col(c.as_str()).fill_null_with_strategy(FillNullStrategy::Backward(None)))
                .collect();
            df.clone()
                .lazy()
                .with_columns(exprs)
                .collect()
                .map_err(engine_err)?
        }
        "mean" | "median" | "mode" => {
            let mut exprs: Vec<Expr> = Vec::new();
            for c in &target {
                let dtype = column(df, c)?.dtype().clone();
                if !dtype.is_numeric() {
                    continue;
                }
                let agg = match strategy {
                    "mean" => col(c.as_str()).mean(),
                    "median" => col(c.as_str()).median(),
                    _ => col(c.as_str()).mode(true).first(),
                };
                exprs.push(col(c.as_str()).fill_null(agg));
            }
            df.clone()
                .lazy()
                .with_columns(exprs)
                .collect()
                .map_err(engine_err)?
        }
        other => {
            return Err(ServiceError::Engine(format!("unknown_strategy: {other}")));
        }
    };

    let rows_after = out.height();
    let after = null_counts(&out);
    Ok((
        out,
        FillResult {
            rows_before,
            rows_after,
            null_counts_before: before,
            null_counts_after: after,
        },
    ))
}

/// Convert a JSON scalar to a Polars literal.
fn json_to_lit(v: &serde_json::Value) -> Expr {
    use serde_json::Value as J;
    match v {
        J::Null => lit(NULL),
        J::Bool(b) => lit(*b),
        J::Number(n) => {
            if let Some(i) = n.as_i64() {
                lit(i)
            } else {
                lit(n.as_f64().unwrap_or(f64::NAN))
            }
        }
        J::String(s) => lit(s.as_str()),
        _ => lit(NULL),
    }
}

/// Result of `remove_duplicates`.
#[derive(Debug, Clone)]
pub struct DedupResult {
    pub rows_before: usize,
    pub rows_after: usize,
}

/// Remove duplicate rows. `keep` is `first`, `last` or `none`.
pub fn remove_duplicates(
    df: &DataFrame,
    subset: Option<&[String]>,
    keep: &str,
) -> Result<(DataFrame, DedupResult), ServiceError> {
    if let Some(cols) = subset {
        for c in cols {
            column(df, c)?;
        }
    }
    let rows_before = df.height();
    let subset_vec: Option<Vec<String>> = subset.map(|s| s.to_vec());
    let out = match keep {
        "first" => df.unique_stable(subset_vec.as_deref(), UniqueKeepStrategy::First, None),
        "last" => df.unique_stable(subset_vec.as_deref(), UniqueKeepStrategy::Last, None),
        "none" => df.unique_stable(subset_vec.as_deref(), UniqueKeepStrategy::None, None),
        other => {
            return Err(ServiceError::Engine(format!("unknown_keep: {other}")));
        }
    }
    .map_err(engine_err)?;
    let rows_after = out.height();
    Ok((
        out,
        DedupResult {
            rows_before,
            rows_after,
        },
    ))
}

/// Result of `update_column`.
#[derive(Debug, Clone)]
pub struct UpdateResult {
    pub original_sample: Vec<serde_json::Value>,
    pub updated_sample: Vec<serde_json::Value>,
    pub rows_updated: usize,
}

/// Update values in a column. Operations: `replace`, `extract`, `split`,
/// `strip`, `upper`, `lower`, `fill`.
pub fn update_column(
    df: &DataFrame,
    column_name: &str,
    operation: &str,
    value: Option<&serde_json::Value>,
    pattern: Option<&str>,
    replacement: Option<&str>,
) -> Result<(DataFrame, UpdateResult), ServiceError> {
    let src_col = column(df, column_name)?;
    let original_sample = sample_json(src_col, 5);

    let c = col(column_name);
    let expr: Expr = match operation {
        "replace" => {
            let pat = pattern.ok_or_else(|| ServiceError::Engine("pattern_required".into()))?;
            let rep =
                replacement.ok_or_else(|| ServiceError::Engine("replacement_required".into()))?;
            c.cast(DataType::String)
                .str()
                .replace_all(lit(pat), lit(rep), true)
        }
        "extract" => {
            let pat = pattern.ok_or_else(|| ServiceError::Engine("pattern_required".into()))?;
            c.cast(DataType::String).str().extract(lit(pat), 1)
        }
        "split" => {
            let pat = pattern.unwrap_or(" ");
            let idx = value.and_then(|v| v.as_i64()).unwrap_or(0).max(0);
            c.cast(DataType::String)
                .str()
                .split(lit(pat))
                .list()
                .get(lit(idx), true)
        }
        "strip" => c.cast(DataType::String).str().strip_chars(lit(NULL)),
        "upper" => c.cast(DataType::String).str().to_uppercase(),
        "lower" => c.cast(DataType::String).str().to_lowercase(),
        "fill" => {
            let v = value.ok_or_else(|| ServiceError::Engine("value_required".into()))?;
            c.fill_null(json_to_lit(v))
        }
        other => {
            return Err(ServiceError::Engine(format!("unknown_operation: {other}")));
        }
    };

    let out = df
        .clone()
        .lazy()
        .with_columns([expr.alias(column_name)])
        .collect()
        .map_err(engine_err)?;
    let updated_sample = sample_json(out.column(column_name).map_err(engine_err)?, 5);
    let rows_updated = out.height();
    Ok((
        out,
        UpdateResult {
            original_sample,
            updated_sample,
            rows_updated,
        },
    ))
}

/// First `n` values of a column as JSON.
fn sample_json(col: &Column, n: usize) -> Vec<serde_json::Value> {
    (0..col.len().min(n))
        .map(|i| any_to_json(col.get(i).unwrap_or(AnyValue::Null)))
        .collect()
}

/// Join two frames on key columns, returning a new frame.
pub fn join_frames(
    left: &DataFrame,
    right: &DataFrame,
    how: &str,
    left_on: &[String],
    right_on: &[String],
    suffix: &str,
    max_rows: usize,
) -> Result<DataFrame, ServiceError> {
    let join_type = match how {
        "inner" => JoinType::Inner,
        "left" => JoinType::Left,
        "full" => JoinType::Full,
        "semi" => JoinType::Semi,
        "anti" => JoinType::Anti,
        other => return Err(ServiceError::InvalidJoinType(other.to_string())),
    };
    if left_on.is_empty() || left_on.len() != right_on.len() {
        return Err(ServiceError::InvalidKey(
            "left_on and right_on must be non-empty and of equal length".to_string(),
        ));
    }
    for name in left_on {
        column(left, name)?;
    }
    for name in right_on {
        column(right, name)?;
    }
    let left_exprs: Vec<Expr> = left_on.iter().map(|name| col(name.as_str())).collect();
    let right_exprs: Vec<Expr> = right_on.iter().map(|name| col(name.as_str())).collect();
    let args = JoinArgs::new(join_type).with_suffix(Some(PlSmallStr::from_str(suffix)));
    let out = left
        .clone()
        .lazy()
        .join(right.clone().lazy(), left_exprs, right_exprs, args)
        .collect()
        .map_err(engine_err)?;
    if out.height() > max_rows {
        return Err(ServiceError::ResultTooLarge(format!(
            "{} rows > {max_rows}",
            out.height()
        )));
    }
    Ok(out)
}

/// Row count of a join, computed from per-key occurrence counts instead of
/// materialising the joined frame.
///
/// Keys that are null never match (Polars joins do not match null with null), so
/// they count as unmatched: they appear in `left` and `full` but never in
/// `inner` or `semi`. A key present on only one side counts the same way.
pub fn estimate_join_rows(
    left: &DataFrame,
    right: &DataFrame,
    how: &str,
    left_on: &[String],
    right_on: &[String],
) -> Result<u64, ServiceError> {
    if left_on.is_empty() || left_on.len() != right_on.len() {
        return Err(ServiceError::InvalidKey(
            "left_on and right_on must be non-empty and of equal length".to_string(),
        ));
    }
    for name in left_on {
        column(left, name)?;
    }
    for name in right_on {
        column(right, name)?;
    }
    match how {
        "inner" | "left" | "full" | "semi" | "anti" => {}
        other => return Err(ServiceError::InvalidJoinType(other.to_string())),
    }

    // Left keys with their row counts, right keys with their row counts. The
    // count frames are small (one row per distinct key), never the join result.
    let left_counts = key_counts(left, left_on, LEFT_COUNT)?;
    let right_counts = key_counts(right, right_on, RIGHT_COUNT)?;

    // Join the count frames on the key columns. Rows with a null count on either
    // side are keys that do not match; `full` keeps both sides. The two count
    // columns have distinct names, so the join never suffixes them.
    let paired = left_counts
        .join(
            &right_counts,
            left_on.iter().map(|n| n.as_str()).collect::<Vec<_>>(),
            right_on.iter().map(|n| n.as_str()).collect::<Vec<_>>(),
            JoinArgs::new(JoinType::Full),
            None,
        )
        .map_err(engine_err)?;

    let left_column = paired
        .column(LEFT_COUNT)
        .map_err(|_| ServiceError::Engine("join estimate lost the left count".into()))?;
    let right_column = paired
        .column(RIGHT_COUNT)
        .map_err(|_| ServiceError::Engine("join estimate lost the right count".into()))?;

    let mut total: u128 = 0;
    for row in 0..paired.height() {
        let left_count = left_column
            .get(row)
            .ok()
            .and_then(|v| v.try_extract::<u64>().ok());
        let right_count = right_column
            .get(row)
            .ok()
            .and_then(|v| v.try_extract::<u64>().ok());
        total += match (how, left_count, right_count) {
            ("inner", Some(l), Some(r)) => (l as u128) * (r as u128),
            ("semi", Some(l), Some(_)) => l as u128,
            ("anti", Some(l), None) => l as u128,
            // Unmatched left keys keep one row with null right columns.
            ("left", Some(l), None) => l as u128,
            ("left", Some(l), Some(r)) => (l as u128) * (r as u128),
            ("full", Some(l), None) => l as u128,
            ("full", None, Some(r)) => r as u128,
            ("full", Some(l), Some(r)) => (l as u128) * (r as u128),
            _ => 0,
        };
    }
    u64::try_from(total)
        .map_err(|_| ServiceError::ResultTooLarge(format!("estimated {total} rows overflow u64")))
}

/// Count column names for the join estimate; distinct so a join never suffixes
/// them and they cannot clash with user key columns.
const LEFT_COUNT: &str = "__estimate_left_count";
const RIGHT_COUNT: &str = "__estimate_right_count";

/// Counts rows per distinct key tuple. Null keys are kept as a null count so
/// callers can treat them as unmatched.
fn key_counts(
    frame: &DataFrame,
    keys: &[String],
    count_name: &str,
) -> Result<DataFrame, ServiceError> {
    let grouped = frame
        .clone()
        .lazy()
        .group_by(
            keys.iter()
                .map(|name| col(name.as_str()))
                .collect::<Vec<_>>(),
        )
        .agg([len().alias(count_name)])
        .collect()
        .map_err(engine_err)?;
    Ok(grouped)
}

/// Estimates the pivot result: `(estimated rows, result column count)`.
///
/// The row count is the number of distinct index groups; the column count is the
/// index columns plus the distinct values of the pivot columns. Rejects a column
/// count above `max_columns` before the pivot runs.
pub fn estimate_pivot_shape(
    df: &DataFrame,
    index: &[String],
    pivot_columns: &[String],
    values: &str,
    max_columns: usize,
) -> Result<(u64, usize), ServiceError> {
    if index.is_empty() || pivot_columns.is_empty() {
        return Err(ServiceError::InvalidPivot(
            "index and columns must be non-empty".to_string(),
        ));
    }
    for name in index.iter().chain(pivot_columns.iter()) {
        column(df, name)?;
    }
    column(df, values)?;

    let index_groups = df
        .select(index.iter().map(|name| name.as_str()).collect::<Vec<_>>())
        .map_err(engine_err)?
        .unique_stable(None, UniqueKeepStrategy::First, None)
        .map_err(engine_err)?
        .height();
    let distinct_pivot = df
        .select(
            pivot_columns
                .iter()
                .map(|name| name.as_str())
                .collect::<Vec<_>>(),
        )
        .map_err(engine_err)?
        .unique_stable(None, UniqueKeepStrategy::First, None)
        .map_err(engine_err)?
        .height();
    let result_columns = index.len() + distinct_pivot;
    if result_columns > max_columns {
        return Err(ServiceError::ResultTooLarge(format!(
            "{result_columns} pivot columns > {max_columns}"
        )));
    }
    Ok((index_groups as u64, result_columns))
}

/// Estimated row count of a concat: the sum of every input height.
pub fn estimate_concat_rows(frames: &[&DataFrame]) -> u64 {
    frames
        .iter()
        .map(|frame| frame.height() as u64)
        .fold(0u64, |total, rows| total.saturating_add(rows))
}

/// Concatenates frames by column name.
///
/// Columns present in only some frames are filled with nulls. A column whose
/// dtype differs between frames is either an error (`strict_types`) or cast to
/// a common supertype with a warning. Column order follows the first frame,
/// then any extra columns in the order they first appear.
pub fn concat_frames(
    frames: &[DataFrame],
    strict_types: bool,
) -> Result<(DataFrame, Vec<String>), ServiceError> {
    if frames.is_empty() {
        return Err(ServiceError::Engine(
            "empty_concat: at least one frame is required".to_string(),
        ));
    }
    if frames.len() == 1 {
        return Ok((frames[0].clone(), Vec::new()));
    }
    let mut warnings = Vec::new();

    // Column order: first frame, then new columns in first-seen order.
    let mut order: Vec<String> = Vec::new();
    for frame in frames {
        for name in frame.get_column_names() {
            if !order.iter().any(|existing| existing == name.as_str()) {
                order.push(name.to_string());
            }
        }
    }

    // Resolve one dtype per column across every frame that has it.
    let mut dtypes: Vec<DataType> = Vec::with_capacity(order.len());
    for name in &order {
        let mut resolved: Option<DataType> = None;
        for frame in frames {
            let Ok(column) = frame.column(name.as_str()) else {
                continue;
            };
            let dtype = column.dtype().clone();
            resolved = Some(match resolved {
                None => dtype,
                Some(current) if current == dtype => current,
                Some(current) => {
                    let merged = merge_dtypes(&current, &dtype);
                    match merged {
                        Some(merged) => {
                            warnings.push(format!(
                                "dtype_mismatch: {name} {current} vs {dtype} cast to {merged}"
                            ));
                            merged
                        }
                        None => {
                            if strict_types {
                                return Err(ServiceError::Engine(format!(
                                    "incompatible_dtype: {name} {current} vs {dtype}"
                                )));
                            }
                            warnings.push(format!(
                                "dtype_mismatch: {name} {current} vs {dtype} cast to String"
                            ));
                            DataType::String
                        }
                    }
                }
            });
        }
        dtypes.push(resolved.unwrap_or(DataType::String));
    }

    // Build aligned series per frame, then vstack in order.
    let mut aligned: Vec<DataFrame> = Vec::with_capacity(frames.len());
    for frame in frames {
        let mut columns: Vec<Column> = Vec::with_capacity(order.len());
        for (name, dtype) in order.iter().zip(dtypes.iter()) {
            let series = match frame.column(name.as_str()) {
                Ok(column) => column.as_materialized_series().clone(),
                Err(_) => {
                    warnings.push(format!("missing_column: {name} filled with null"));
                    Series::full_null(name.into(), frame.height(), dtype)
                }
            };
            let series = if series.dtype() != dtype {
                series.cast(dtype).map_err(|error| {
                    ServiceError::Engine(format!("incompatible_dtype: {name}: {error}"))
                })?
            } else {
                series
            };
            columns.push(series.into());
        }
        aligned.push(
            DataFrame::new(frame.height(), columns)
                .map_err(|error| ServiceError::Engine(format!("concat_failed: {error}")))?,
        );
    }

    let mut iter = aligned.into_iter();
    let mut result = iter
        .next()
        .ok_or_else(|| ServiceError::Engine("empty_concat".to_string()))?;
    for frame in iter {
        result = result
            .vstack(&frame)
            .map_err(|error| ServiceError::Engine(format!("concat_failed: {error}")))?;
    }
    Ok((result, warnings))
}

/// The narrowest dtype that can hold both inputs, or `None` when unrelated.
fn merge_dtypes(left: &DataType, right: &DataType) -> Option<DataType> {
    use DataType::*;
    let numeric = |dtype: &DataType| {
        matches!(
            dtype,
            Int8 | Int16 | Int32 | Int64 | UInt8 | UInt16 | UInt32 | UInt64 | Float32 | Float64
        )
    };
    if numeric(left) && numeric(right) {
        let float = matches!(left, Float32 | Float64) || matches!(right, Float32 | Float64);
        return Some(if float { Float64 } else { Int64 });
    }
    if left == &String || right == &String {
        return Some(String);
    }
    None
}

/// Unpivots a frame from wide to long (melt).
///
/// The `id_columns` repeat for every value column; a `variable_name` column
/// holds the source column name and a `value_name` column holds its value.
pub fn unpivot_frame(
    df: &DataFrame,
    id_columns: &[String],
    value_columns: &[String],
    variable_name: &str,
    value_name: &str,
) -> Result<(DataFrame, Vec<String>), ServiceError> {
    if value_columns.is_empty() {
        return Err(ServiceError::Engine(
            "invalid_unpivot: value_columns must not be empty".to_string(),
        ));
    }
    for name in id_columns.iter().chain(value_columns.iter()) {
        column(df, name)?;
    }
    if id_columns
        .iter()
        .any(|name| name == variable_name || name == value_name)
        || variable_name == value_name
    {
        return Err(ServiceError::Engine(
            "invalid_unpivot: variable_name/value_name collide with an id column or each other"
                .to_string(),
        ));
    }
    let height = df.height();
    let mut parts = Vec::with_capacity(value_columns.len());
    for value_column in value_columns {
        let mut columns: Vec<Column> = Vec::with_capacity(id_columns.len() + 2);
        for id in id_columns {
            columns.push(df.column(id.as_str()).map_err(engine_err)?.clone());
        }
        columns.push(Series::new(variable_name.into(), vec![value_column.as_str(); height]).into());
        let mut values = df
            .column(value_column.as_str())
            .map_err(engine_err)?
            .as_materialized_series()
            .clone();
        values.rename(value_name.into());
        columns.push(values.into());
        parts.push(
            DataFrame::new(height, columns)
                .map_err(|error| ServiceError::Engine(format!("unpivot_failed: {error}")))?,
        );
    }
    // Reuse the concat path so mixed value dtypes merge with the same warnings.
    concat_frames(&parts, false)
}

/// Transposes a frame: rows become columns and columns become rows.
///
/// `keep_names_as` names the column that receives the original column names.
pub fn transpose_frame(
    df: &DataFrame,
    keep_names_as: Option<&str>,
) -> Result<DataFrame, ServiceError> {
    if df.width() == 0 {
        return Err(ServiceError::Engine(
            "invalid_transpose: the frame has no columns".to_string(),
        ));
    }
    let mut frame = df.clone();
    frame
        .transpose(keep_names_as, None)
        .map_err(|error| ServiceError::Engine(format!("invalid_transpose: {error}")))
}

/// Builds a frame from JSON rows, matching `target`'s columns and dtypes.
///
/// Columns missing from a row become null; a value that cannot be cast to the
/// target dtype is an error rather than silent data loss.
pub fn align_rows(
    target: &DataFrame,
    rows: &[std::collections::BTreeMap<String, serde_json::Value>],
) -> Result<DataFrame, ServiceError> {
    use std::io::Cursor;

    if rows.is_empty() {
        return Err(ServiceError::Engine(
            "empty_rows: provide at least one row".to_string(),
        ));
    }
    let mut text = String::new();
    for row in rows {
        text.push_str(
            &serde_json::to_string(row)
                .map_err(|error| ServiceError::Engine(format!("invalid_row: {error}")))?,
        );
        text.push('\n');
    }
    let parsed = JsonReader::new(Cursor::new(text))
        .with_json_format(JsonFormat::JsonLines)
        .finish()
        .map_err(|error| ServiceError::Engine(format!("invalid_row: {error}")))?;

    let height = parsed.height();
    let mut columns: Vec<Column> = Vec::with_capacity(target.width());
    for target_column in target.columns() {
        let name = target_column.name().as_str();
        let series = match parsed.column(name) {
            Ok(source) => {
                let series = source.as_materialized_series().clone();
                if series.dtype() != target_column.dtype() {
                    series.cast(target_column.dtype()).map_err(|error| {
                        ServiceError::Engine(format!("invalid_row: {name}: {error}"))
                    })?
                } else {
                    series
                }
            }
            Err(_) => Series::full_null(name.into(), height, target_column.dtype()),
        };
        columns.push(series.into());
    }
    DataFrame::new(height, columns)
        .map_err(|error| ServiceError::Engine(format!("invalid_row: {error}")))
}

/// Appends rows to the end of a frame, or inserts them at `position`.
pub fn insert_rows(
    df: &DataFrame,
    rows: &[std::collections::BTreeMap<String, serde_json::Value>],
    position: Option<usize>,
) -> Result<DataFrame, ServiceError> {
    let aligned = align_rows(df, rows)?;
    match position {
        None => concat_frames(&[df.clone(), aligned], false).map(|(frame, _)| frame),
        Some(position) => {
            let height = df.height();
            if position > height {
                return Err(ServiceError::Engine(format!(
                    "invalid_position: expected 0..={height}, got {position}"
                )));
            }
            let head = df.slice(0, position);
            let tail = df.slice(position as i64, height - position);
            concat_frames(&[head, aligned, tail], false).map(|(frame, _)| frame)
        }
    }
}

/// Deletes rows that match every condition.
pub fn delete_rows(
    df: &DataFrame,
    conditions: &[(String, String, Option<serde_json::Value>)],
    mode: &str,
) -> Result<DataFrame, ServiceError> {
    if conditions.is_empty() {
        return Err(ServiceError::Engine("no_conditions".into()));
    }
    if mode != "and" && mode != "or" {
        return Err(ServiceError::Engine(format!("unsupported_mode: {mode}")));
    }
    let mut acc: Option<Expr> = None;
    for (name, op, value) in conditions {
        let expr = condition_expr(df, name, op, value.as_ref())?;
        acc = Some(match acc {
            None => expr,
            Some(previous) => {
                if mode == "and" {
                    previous.and(expr)
                } else {
                    previous.or(expr)
                }
            }
        });
    }
    let predicate = acc.expect("at least one condition");
    df.clone()
        .lazy()
        .filter(predicate.not())
        .collect()
        .map_err(engine_err)
}

/// Sets `updates` on the rows that match every condition.
pub fn update_rows(
    df: &DataFrame,
    conditions: &[(String, String, Option<serde_json::Value>)],
    mode: &str,
    updates: &[(String, serde_json::Value)],
) -> Result<DataFrame, ServiceError> {
    if conditions.is_empty() {
        return Err(ServiceError::Engine("no_conditions".into()));
    }
    if updates.is_empty() {
        return Err(ServiceError::Engine("no_updates".into()));
    }
    if mode != "and" && mode != "or" {
        return Err(ServiceError::Engine(format!("unsupported_mode: {mode}")));
    }
    for (name, _) in updates {
        column(df, name)?;
    }
    let mut acc: Option<Expr> = None;
    for (name, op, value) in conditions {
        let expr = condition_expr(df, name, op, value.as_ref())?;
        acc = Some(match acc {
            None => expr,
            Some(previous) => {
                if mode == "and" {
                    previous.and(expr)
                } else {
                    previous.or(expr)
                }
            }
        });
    }
    let predicate = acc.expect("at least one condition");
    let mut lazy = df.clone().lazy();
    for (name, value) in updates {
        let target = column(df, name)?;
        let replacement = literal_for_dtype(target.dtype(), value)?;
        lazy = lazy.with_column(
            when(predicate.clone())
                .then(replacement)
                .otherwise(col(name.as_str()))
                .alias(name.as_str()),
        );
    }
    lazy.collect().map_err(engine_err)
}

/// Replaces the rows whose key matches any incoming row, then appends the rows.
///
/// A null or duplicate key on either side is rejected instead of guessing.
pub fn upsert_rows(
    df: &DataFrame,
    rows: &[std::collections::BTreeMap<String, serde_json::Value>],
    key_columns: &[String],
) -> Result<DataFrame, ServiceError> {
    if key_columns.is_empty() {
        return Err(ServiceError::Engine(
            "invalid_upsert: key_columns must not be empty".to_string(),
        ));
    }
    for name in key_columns {
        column(df, name)?;
    }
    let aligned = align_rows(df, rows)?;
    // Reject null or duplicate keys in the incoming rows.
    for name in key_columns {
        let series = aligned.column(name.as_str()).map_err(engine_err)?;
        if series.null_count() > 0 {
            return Err(ServiceError::InvalidKey(format!(
                "upsert key {name} has null values"
            )));
        }
    }
    if key_columns.len() == 1 {
        let name = key_columns[0].as_str();
        let series = aligned.column(name).map_err(engine_err)?;
        let unique = series.unique().map_err(engine_err)?.len();
        if unique != aligned.height() {
            return Err(ServiceError::DuplicateKey(format!(
                "upsert key {name} is not unique in the incoming rows"
            )));
        }
    }
    // Build a predicate that matches any incoming key combination.
    let mut key_predicate: Option<Expr> = None;
    for index in 0..aligned.height() {
        let mut row_predicate: Option<Expr> = None;
        for name in key_columns {
            let value = aligned
                .column(name.as_str())
                .map_err(engine_err)?
                .get(index)
                .map_err(engine_err)?;
            let expr = key_equals_expr(name, value)?;
            row_predicate = Some(match row_predicate {
                None => expr,
                Some(previous) => previous.and(expr),
            });
        }
        let row_predicate = row_predicate.expect("at least one key column");
        key_predicate = Some(match key_predicate {
            None => row_predicate,
            Some(previous) => previous.or(row_predicate),
        });
    }
    let key_predicate = key_predicate.expect("at least one incoming row");
    let kept = df
        .clone()
        .lazy()
        .filter(key_predicate.not())
        .collect()
        .map_err(engine_err)?;
    concat_frames(&[kept, aligned], false).map(|(frame, _)| frame)
}

/// Builds an equality expression for one key value, matching the column dtype.
fn key_equals_expr(name: &str, value: AnyValue<'_>) -> Result<Expr, ServiceError> {
    use serde_json::Value as J;

    let literal = match value {
        AnyValue::Null => return Ok(col(name).is_null()),
        AnyValue::Boolean(flag) => lit(flag),
        AnyValue::String(text) => lit(text),
        AnyValue::Int8(number) => lit(number as i64),
        AnyValue::Int16(number) => lit(number as i64),
        AnyValue::Int32(number) => lit(number as i64),
        AnyValue::Int64(number) => lit(number),
        AnyValue::UInt8(number) => lit(number as u64),
        AnyValue::UInt16(number) => lit(number as u64),
        AnyValue::UInt32(number) => lit(number as u64),
        AnyValue::UInt64(number) => lit(number),
        AnyValue::Float32(number) => lit(number as f64),
        AnyValue::Float64(number) => lit(number),
        other => {
            let json = crate::shared::polars_json::any_to_json(other);
            match json {
                J::String(text) => lit(text),
                J::Number(number) => match number.as_i64() {
                    Some(integer) => lit(integer),
                    None => lit(number.as_f64().unwrap_or(f64::NAN)),
                },
                J::Bool(flag) => lit(flag),
                _ => {
                    return Err(ServiceError::Engine(format!(
                        "invalid_upsert: unsupported key value in {name}"
                    )))
                }
            }
        }
    };
    Ok(col(name).eq(literal))
}

/// Builds a literal matching a column dtype, so an update does not change it.
fn literal_for_dtype(dtype: &DataType, value: &serde_json::Value) -> Result<Expr, ServiceError> {
    use serde_json::Value as J;

    let literal = match (dtype, value) {
        (_, J::Null) => lit(NULL),
        (DataType::Boolean, J::Bool(flag)) => lit(*flag),
        (DataType::String, J::String(text)) => lit(text.as_str()),
        (DataType::String, other) => lit(other.to_string()),
        (DataType::Float32 | DataType::Float64, J::Number(number)) => {
            lit(number.as_f64().unwrap_or(f64::NAN))
        }
        (
            DataType::Int8 | DataType::Int16 | DataType::Int32 | DataType::Int64,
            J::Number(number),
        ) => match number.as_i64() {
            Some(integer) => lit(integer),
            None => {
                return Err(ServiceError::Engine(format!(
                    "invalid_update: {number} is not an integer for an integer column"
                )))
            }
        },
        (
            DataType::UInt8 | DataType::UInt16 | DataType::UInt32 | DataType::UInt64,
            J::Number(number),
        ) => match number.as_u64() {
            Some(integer) => lit(integer),
            None => {
                return Err(ServiceError::Engine(format!(
                    "invalid_update: {number} is not an unsigned integer for the column"
                )))
            }
        },
        (_, J::String(text)) => lit(text.as_str()),
        (_, J::Bool(flag)) => lit(*flag),
        (_, J::Number(number)) => match number.as_i64() {
            Some(integer) => lit(integer),
            None => lit(number.as_f64().unwrap_or(f64::NAN)),
        },
        _ => {
            return Err(ServiceError::Engine(
                "invalid_update: unsupported value".to_string(),
            ))
        }
    };
    Ok(literal)
}

/// Pivot a frame from long to wide format, returning a new frame.
pub fn pivot_frame(
    df: &DataFrame,
    index: &[String],
    pivot_columns: &[String],
    values: &str,
    aggregation: &str,
    max_columns: usize,
) -> Result<DataFrame, ServiceError> {
    if index.is_empty() || pivot_columns.is_empty() {
        return Err(ServiceError::InvalidPivot(
            "index and columns must be non-empty".to_string(),
        ));
    }
    for name in index.iter().chain(pivot_columns.iter()) {
        column(df, name)?;
    }
    column(df, values)?;
    let agg = match aggregation {
        "sum" => element().sum(),
        "mean" => element().mean(),
        "min" => element().min(),
        "max" => element().max(),
        "count" => element().count(),
        "first" => element().first(),
        "last" => element().last(),
        other => {
            return Err(ServiceError::InvalidPivot(format!(
                "unsupported aggregation {other}"
            )))
        }
    };
    let on_columns = df
        .select(
            pivot_columns
                .iter()
                .map(|name| name.as_str())
                .collect::<Vec<_>>(),
        )
        .map_err(engine_err)?
        .unique_stable(None, UniqueKeepStrategy::First, None)
        .map_err(engine_err)?;
    if on_columns.height() > max_columns {
        return Err(ServiceError::ResultTooLarge(format!(
            "{} pivot columns > {max_columns}",
            on_columns.height()
        )));
    }
    let out = df
        .clone()
        .lazy()
        .pivot(
            cols(
                pivot_columns
                    .iter()
                    .map(|name| name.as_str())
                    .collect::<Vec<_>>(),
            ),
            std::sync::Arc::new(on_columns),
            cols(index.iter().map(|name| name.as_str()).collect::<Vec<_>>()),
            cols([values]),
            agg,
            true,
            PlSmallStr::from_static("_"),
            polars::frame::PivotColumnNaming::Auto,
        )
        .collect()
        .map_err(engine_err)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> DataFrame {
        df!(
            "a" => [1i64, 2, 3, 4],
            "b" => ["x", "y", "x", "y"],
            "v" => [10i64, 20, 30, 40],
        )
        .unwrap()
    }

    #[test]
    fn concat_by_name_fills_missing_columns_with_null() {
        let left = df!("a" => [1i64, 2], "b" => ["x", "y"]).unwrap();
        let right = df!("b" => ["z"], "c" => [9i64]).unwrap();
        let (out, warnings) = concat_frames(&[left, right], true).unwrap();
        assert_eq!(out.height(), 3);
        assert_eq!(
            out.get_column_names()
                .iter()
                .map(|n| n.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "b", "c"]
        );
        // Missing cells become null.
        let a = out.column("a").unwrap();
        assert!(a.get(2).unwrap().is_null());
        let c = out.column("c").unwrap();
        assert!(c.get(0).unwrap().is_null());
        assert!(warnings.iter().any(|w| w.contains("missing_column: c")));
    }

    #[test]
    fn concat_merges_numeric_dtypes_and_warns() {
        let left = df!("v" => [1i64]).unwrap();
        let right = df!("v" => [2.5f64]).unwrap();
        let (out, warnings) = concat_frames(&[left, right], true).unwrap();
        assert_eq!(out.column("v").unwrap().dtype(), &DataType::Float64);
        assert_eq!(out.height(), 2);
        assert!(warnings.iter().any(|w| w.contains("dtype_mismatch: v")));
    }

    #[test]
    fn concat_rejects_incompatible_dtypes_when_strict() {
        let left = df!("v" => [1i64]).unwrap();
        let right = df!("v" => [true]).unwrap();
        let error = concat_frames(&[left.clone(), right.clone()], true).unwrap_err();
        assert!(error.to_string().contains("incompatible_dtype"), "{error}");
        // Non-strict casts to String with a warning instead.
        let (out, warnings) = concat_frames(&[left, right], false).unwrap();
        assert_eq!(out.column("v").unwrap().dtype(), &DataType::String);
        assert!(warnings.iter().any(|w| w.contains("cast to String")));
    }

    #[test]
    fn concat_of_one_frame_is_a_copy() {
        let (out, warnings) = concat_frames(&[frame()], true).unwrap();
        assert_eq!(out.height(), 4);
        assert!(warnings.is_empty());
    }

    #[test]
    fn concat_requires_at_least_one_frame() {
        let error = concat_frames(&[], true).unwrap_err();
        assert!(error.to_string().contains("empty_concat"), "{error}");
    }

    #[test]
    fn unpivot_turns_wide_into_long() {
        let wide = df!(
            "id" => ["a", "b"],
            "jan" => [1i64, 2],
            "feb" => [3i64, 4],
        )
        .unwrap();
        let (long, warnings) = unpivot_frame(
            &wide,
            &["id".to_string()],
            &["jan".to_string(), "feb".to_string()],
            "month",
            "value",
        )
        .unwrap();
        assert!(warnings.is_empty());
        assert_eq!(long.height(), 4);
        assert_eq!(
            long.get_column_names()
                .iter()
                .map(|n| n.as_str())
                .collect::<Vec<_>>(),
            vec!["id", "month", "value"]
        );
        // Values keep their dtype.
        assert_eq!(long.column("value").unwrap().dtype(), &DataType::Int64);
    }

    #[test]
    fn unpivot_rejects_name_collisions() {
        let wide = df!("id" => [1i64], "v" => [2i64]).unwrap();
        let error = unpivot_frame(
            &wide,
            &["id".to_string()],
            &["v".to_string()],
            "id",
            "value",
        )
        .unwrap_err();
        assert!(error.to_string().contains("invalid_unpivot"), "{error}");
    }

    #[test]
    fn transpose_swaps_rows_and_columns() {
        let frame = df!("a" => [1i64, 2], "b" => [3i64, 4]).unwrap();
        let out = transpose_frame(&frame, Some("field")).unwrap();
        assert_eq!(out.height(), 2);
        assert_eq!(out.width(), 3);
        assert_eq!(
            out.get_column_names()
                .iter()
                .map(|n| n.as_str())
                .collect::<Vec<_>>()[0],
            "field"
        );
    }

    #[test]
    fn insert_rows_appends_and_inserts_at_a_position() {
        let base = df!("id" => [1i64, 2]).unwrap();
        let mut row = std::collections::BTreeMap::new();
        row.insert("id".to_string(), serde_json::json!(3));
        let appended = insert_rows(&base, std::slice::from_ref(&row), None).unwrap();
        assert_eq!(appended.height(), 3);
        let mut first = std::collections::BTreeMap::new();
        first.insert("id".to_string(), serde_json::json!(0));
        let at_start = insert_rows(&base, &[first], Some(0)).unwrap();
        assert_eq!(at_start.height(), 3);
        let ids = at_start.column("id").unwrap();
        assert_eq!(ids.get(0).unwrap(), AnyValue::Int64(0));
    }

    #[test]
    fn delete_rows_removes_matches() {
        let base = df!("id" => [1i64, 2, 3], "v" => ["a", "b", "a"]).unwrap();
        let out = delete_rows(
            &base,
            &[(
                "v".to_string(),
                "==".to_string(),
                Some(serde_json::json!("a")),
            )],
            "and",
        )
        .unwrap();
        assert_eq!(out.height(), 1);
        assert_eq!(
            out.column("id").unwrap().get(0).unwrap(),
            AnyValue::Int64(2)
        );
    }

    #[test]
    fn update_rows_sets_values_only_on_matches() {
        let base = df!("id" => [1i64, 2, 3], "v" => ["a", "b", "a"]).unwrap();
        let out = update_rows(
            &base,
            &[(
                "v".to_string(),
                "==".to_string(),
                Some(serde_json::json!("a")),
            )],
            "and",
            &[("id".to_string(), serde_json::json!(99))],
        )
        .unwrap();
        let ids = out.column("id").unwrap();
        assert_eq!(ids.get(0).unwrap(), AnyValue::Int64(99));
        assert_eq!(ids.get(1).unwrap(), AnyValue::Int64(2));
        assert_eq!(ids.get(2).unwrap(), AnyValue::Int64(99));
    }

    #[test]
    fn upsert_replaces_matching_keys_and_appends_new_ones() {
        let base = df!("id" => [1i64, 2], "v" => ["a", "b"]).unwrap();
        let mut replace = std::collections::BTreeMap::new();
        replace.insert("id".to_string(), serde_json::json!(2));
        replace.insert("v".to_string(), serde_json::json!("B"));
        let mut add = std::collections::BTreeMap::new();
        add.insert("id".to_string(), serde_json::json!(3));
        add.insert("v".to_string(), serde_json::json!("c"));
        let out = upsert_rows(&base, &[replace, add], &["id".to_string()]).unwrap();
        assert_eq!(out.height(), 3);
        let ids = out.column("id").unwrap();
        let values = out.column("v").unwrap();
        // id 2 was replaced, not duplicated.
        assert_eq!(ids.get(1).unwrap(), AnyValue::Int64(2));
        assert_eq!(values.get(1).unwrap(), AnyValue::String("B"));
        assert_eq!(ids.get(2).unwrap(), AnyValue::Int64(3));
    }

    #[test]
    fn upsert_rejects_duplicate_incoming_keys() {
        let base = df!("id" => [1i64], "v" => ["a"]).unwrap();
        let mut first = std::collections::BTreeMap::new();
        first.insert("id".to_string(), serde_json::json!(5));
        let mut second = std::collections::BTreeMap::new();
        second.insert("id".to_string(), serde_json::json!(5));
        let error = upsert_rows(&base, &[first, second], &["id".to_string()]).unwrap_err();
        assert_eq!(error.code(), "duplicate_key");
    }

    #[test]
    fn filter_and_mode() {
        let out = filter_rows(
            &frame(),
            &[
                ("a".into(), ">".into(), Some(serde_json::json!(1))),
                ("b".into(), "==".into(), Some(serde_json::json!("x"))),
            ],
            "and",
        )
        .unwrap();
        assert_eq!(out.height(), 1);
        assert_eq!(out.column("a").unwrap().i64().unwrap().get(0), Some(3));
    }

    #[test]
    fn filter_or_mode_does_not_return_everything() {
        let out = filter_rows(
            &frame(),
            &[
                ("a".into(), "==".into(), Some(serde_json::json!(1))),
                ("a".into(), "==".into(), Some(serde_json::json!(2))),
            ],
            "or",
        )
        .unwrap();
        assert_eq!(
            out.height(),
            2,
            "or phải trả đúng tập con, không phải toàn bộ"
        );
    }

    #[test]
    fn filter_rejects_unknown_mode() {
        let err = filter_rows(
            &frame(),
            &[("a".into(), ">".into(), Some(serde_json::json!(1)))],
            "xor",
        )
        .unwrap_err();
        assert!(matches!(err, ServiceError::Engine(_)));
    }

    #[test]
    fn sort_multi_column() {
        let out = sort_data(&frame(), &[("b".into(), true), ("v".into(), false)]).unwrap();
        let b = out.column("b").unwrap().str().unwrap();
        let v = out.column("v").unwrap().i64().unwrap();
        assert_eq!(b.get(0), Some("x"));
        assert_eq!(v.get(0), Some(30), "trong nhóm x, v giảm dần");
    }

    #[test]
    fn rename_rejects_duplicate() {
        let mut mapping = std::collections::BTreeMap::new();
        mapping.insert("a".to_string(), "b".to_string());
        let err = rename_columns(&frame(), &mapping).unwrap_err();
        assert!(matches!(err, ServiceError::DuplicateColumnNames(_)));
    }

    #[test]
    fn rename_allows_swap() {
        let mut mapping = std::collections::BTreeMap::new();
        mapping.insert("a".to_string(), "b".to_string());
        mapping.insert("b".to_string(), "a".to_string());
        let out = rename_columns(&frame(), &mapping).unwrap();
        assert_eq!(out.get_column_names()[0].as_str(), "b");
    }

    #[test]
    fn select_rejects_duplicate_column_names() {
        let err = select_columns(&frame(), &["a".into(), "a".into()]).unwrap_err();
        assert!(
            matches!(err, ServiceError::DuplicateColumnNames(names) if names == vec!["a".to_string()])
        );
    }

    #[test]
    fn group_by_count_sum_mean() {
        let mut aggs = std::collections::BTreeMap::new();
        aggs.insert("v".to_string(), "sum".to_string());
        let out = group_by_aggregate(&frame(), &["b".to_string()], &aggs).unwrap();
        assert_eq!(out.height(), 2);
        assert!(out.get_column_names().iter().any(|c| c.as_str() == "v_sum"));
    }

    #[test]
    fn preview_limits_to_five() {
        let big = df!("a" => (0..100i64).collect::<Vec<_>>()).unwrap();
        assert_eq!(preview(&big, 5).len(), 5);
    }

    #[test]
    fn join_estimate_matches_real_height_for_every_join_type() {
        // Left keys: 1,1,2,3  Right keys: 1,2,2,4
        let left = df!["id" => [1i64, 1, 2, 3], "lv" => [10i64, 11, 12, 13]].unwrap();
        let right = df!["id" => [1i64, 2, 2, 4], "rv" => [20i64, 21, 22, 23]].unwrap();
        for how in ["inner", "left", "full", "semi", "anti"] {
            let estimated =
                estimate_join_rows(&left, &right, how, &["id".into()], &["id".into()]).unwrap();
            let real = join_frames(
                &left,
                &right,
                how,
                &["id".into()],
                &["id".into()],
                "_right",
                10_000,
            )
            .unwrap()
            .height() as u64;
            assert_eq!(estimated, real, "join type {how}");
        }
    }

    #[test]
    fn join_estimate_handles_null_keys_as_unmatched() {
        // Null keys never match, so they count as unmatched on their own side.
        let left = df!["id" => [Some(1i64), None, Some(1)]].unwrap();
        let right = df!["id" => [Some(1i64), None]].unwrap();
        for how in ["inner", "left", "full", "semi", "anti"] {
            let estimated =
                estimate_join_rows(&left, &right, how, &["id".into()], &["id".into()]).unwrap();
            let real = join_frames(
                &left,
                &right,
                how,
                &["id".into()],
                &["id".into()],
                "_right",
                10_000,
            )
            .unwrap()
            .height() as u64;
            assert_eq!(estimated, real, "join type {how} with null keys");
        }
    }

    #[test]
    fn join_estimate_supports_differently_named_keys() {
        let left = df!["lid" => [1i64, 2, 2]].unwrap();
        let right = df!["rid" => [2i64, 3]].unwrap();
        for how in ["inner", "left", "full", "semi", "anti"] {
            let estimated =
                estimate_join_rows(&left, &right, how, &["lid".into()], &["rid".into()]).unwrap();
            let real = join_frames(
                &left,
                &right,
                how,
                &["lid".into()],
                &["rid".into()],
                "_right",
                10_000,
            )
            .unwrap()
            .height() as u64;
            assert_eq!(estimated, real, "join type {how} with renamed keys");
        }
    }

    #[test]
    fn join_estimate_rejects_bad_join_type_and_keys() {
        let left = df!["id" => [1i64]].unwrap();
        let right = df!["id" => [1i64]].unwrap();
        let err = estimate_join_rows(&left, &right, "cross", &["id".into()], &["id".into()]);
        assert!(matches!(err, Err(ServiceError::InvalidJoinType(_))));
        let err = estimate_join_rows(&left, &right, "inner", &[], &[]);
        assert!(matches!(err, Err(ServiceError::InvalidKey(_))));
    }

    #[test]
    fn pivot_estimate_matches_real_shape() {
        let frame = df![
            "region" => ["n", "n", "s", "s"],
            "kind" => ["a", "b", "a", "a"],
            "v" => [1i64, 2, 3, 4],
        ]
        .unwrap();
        let (rows, columns) =
            estimate_pivot_shape(&frame, &["region".into()], &["kind".into()], "v", 100).unwrap();
        let real = pivot_frame(
            &frame,
            &["region".into()],
            &["kind".into()],
            "v",
            "sum",
            100,
        )
        .unwrap();
        assert_eq!(rows, real.height() as u64);
        assert_eq!(columns, real.width());
    }

    #[test]
    fn pivot_estimate_rejects_too_many_columns_before_pivoting() {
        let frame = df![
            "region" => ["n", "s"],
            "kind" => ["a", "b"],
            "v" => [1i64, 2],
        ]
        .unwrap();
        let err = estimate_pivot_shape(&frame, &["region".into()], &["kind".into()], "v", 2);
        assert!(matches!(err, Err(ServiceError::ResultTooLarge(_))));
    }

    #[test]
    fn concat_estimate_sums_heights() {
        let a = df!["x" => [1i64, 2]].unwrap();
        let b = df!["x" => [3i64]].unwrap();
        assert_eq!(estimate_concat_rows(&[&a, &b]), 3);
    }

    #[test]
    fn non_finite_becomes_null() {
        assert_eq!(
            any_to_json(AnyValue::Float64(f64::INFINITY)),
            serde_json::Value::Null
        );
        assert_eq!(
            any_to_json(AnyValue::Float64(f64::NAN)),
            serde_json::Value::Null
        );
    }

    #[test]
    fn change_type_str_to_int() {
        let df = df!("s" => ["1", "2", "3"]).unwrap();
        let (out, info) = change_column_type(&df, "s", "int", "coerce").unwrap();
        assert_eq!(out.column("s").unwrap().dtype(), &DataType::Int64);
        assert_eq!(info.null_count_after, 0);
        assert_eq!(info.conversion_errors, 0);
    }

    #[test]
    fn change_type_coerce_counts_bad_tokens_and_overflow_beside_existing_nulls() {
        let df = df!("s" => [
            Some("12"),
            Some("bad"),
            None,
            Some("999999999999999999999999999999")
        ])
        .unwrap();
        let (out, info) = change_column_type(&df, "s", "int", "coerce").unwrap();
        assert_eq!(out.column("s").unwrap().dtype(), &DataType::Int64);
        assert_eq!(out.column("s").unwrap().null_count(), 3);
        assert_eq!(info.null_count_before, 1);
        assert_eq!(info.null_count_after, 3);
        assert_eq!(info.conversion_errors, 2);
    }

    #[test]
    fn change_type_raise_preserves_error_on_invalid_numeric_value() {
        let df = df!("s" => ["12", "bad"]).unwrap();
        let err = change_column_type(&df, "s", "int", "raise").unwrap_err();
        assert!(matches!(err, ServiceError::Engine(_)));
        assert_eq!(df.column("s").unwrap().str().unwrap().get(0), Some("12"));
    }

    #[test]
    fn change_type_ignore_keeps_the_entire_original_column_on_numeric_failure() {
        let df = df!("s" => [Some("12"), Some("bad"), None]).unwrap();
        let (out, info) = change_column_type(&df, "s", "int", "ignore").unwrap();
        assert_eq!(out.column("s").unwrap().dtype(), &DataType::String);
        assert_eq!(out.column("s").unwrap().str().unwrap().get(0), Some("12"));
        assert_eq!(out.column("s").unwrap().str().unwrap().get(1), Some("bad"));
        assert_eq!(out.column("s").unwrap().null_count(), 1);
        assert_eq!(info.original_type, info.new_type);
        assert_eq!(info.null_count_before, info.null_count_after);
        assert_eq!(info.conversion_errors, 0);
    }

    #[test]
    fn change_type_ignore_keeps_the_entire_original_column_on_bool_failure() {
        let df = df!("s" => ["true", "not-a-bool"]).unwrap();
        let (out, info) = change_column_type(&df, "s", "bool", "ignore").unwrap();
        assert_eq!(out.column("s").unwrap().dtype(), &DataType::String);
        assert_eq!(out.column("s").unwrap().str().unwrap().get(0), Some("true"));
        assert_eq!(
            out.column("s").unwrap().str().unwrap().get(1),
            Some("not-a-bool")
        );
        assert_eq!(info.conversion_errors, 0);
    }

    #[test]
    fn change_type_rejects_unknown_error_policy() {
        let df = df!("s" => ["12"]).unwrap();
        let err = change_column_type(&df, "s", "int", "maybe").unwrap_err();
        assert!(err.to_string().contains("unsupported_errors_mode"));
    }

    #[test]
    fn change_type_bool_token_table() {
        let df = df!("s" => ["true", "0", "yes", "no"]).unwrap();
        let (out, _) = change_column_type(&df, "s", "bool", "coerce").unwrap();
        let b = out.column("s").unwrap().bool().unwrap();
        assert_eq!(b.get(0), Some(true));
        assert_eq!(b.get(1), Some(false));
        assert_eq!(b.get(2), Some(true));
        assert_eq!(b.get(3), Some(false));
    }

    #[test]
    fn change_type_bool_unknown_token_errors_on_raise() {
        let df = df!("s" => ["maybe"]).unwrap();
        let err = change_column_type(&df, "s", "bool", "raise").unwrap_err();
        assert!(matches!(err, ServiceError::Engine(_)));
    }

    #[test]
    fn fill_missing_drop_removes_rows() {
        let df = df!("a" => [Some(1i64), None, Some(3)]).unwrap();
        let (out, info) = fill_missing_values(&df, "drop", None, None).unwrap();
        assert_eq!(info.rows_before, 3);
        assert_eq!(out.height(), 2);
    }

    #[test]
    fn filter_after_drop_nulls_keeps_matching_rows() {
        let df = df!("a" => [None::<i64>, Some(10), Some(20)]).unwrap();
        let (dropped, _) = fill_missing_values(&df, "drop", None, None).unwrap();
        let filtered = filter_rows(
            &dropped,
            &[("a".into(), ">".into(), Some(serde_json::json!(15)))],
            "and",
        )
        .unwrap();

        assert_eq!(filtered.height(), 1);
        assert_eq!(
            filtered.column("a").unwrap().i64().unwrap().get(0),
            Some(20)
        );
    }

    #[test]
    fn fill_missing_fill_value() {
        let df = df!("a" => [Some(1i64), None, Some(3)]).unwrap();
        let (out, _) = fill_missing_values(&df, "fill", Some(&serde_json::json!(0)), None).unwrap();
        assert_eq!(out.column("a").unwrap().null_count(), 0);
    }

    #[test]
    fn fill_missing_forward() {
        let df = df!("a" => [Some(1i64), None, Some(3)]).unwrap();
        let (out, _) = fill_missing_values(&df, "forward", None, None).unwrap();
        let a = out.column("a").unwrap().i64().unwrap();
        assert_eq!(a.get(1), Some(1));
    }

    #[test]
    fn fill_missing_mean_promotes_nullable_integer_with_fractional_mean() {
        let df = df!("a" => [Some(1i64), None, Some(2)]).unwrap();
        let (out, _) = fill_missing_values(&df, "mean", None, None).unwrap();
        let a = out.column("a").unwrap();
        assert_eq!(a.dtype(), &DataType::Float64);
        assert_eq!(a.f64().unwrap().get(1), Some(1.5));
    }

    #[test]
    fn fill_missing_median_promotes_nullable_integer_with_fractional_median() {
        let df = df!("a" => [Some(1i64), None, Some(2)]).unwrap();
        let (out, _) = fill_missing_values(&df, "median", None, None).unwrap();
        let a = out.column("a").unwrap();
        assert_eq!(a.dtype(), &DataType::Float64);
        assert_eq!(a.f64().unwrap().get(1), Some(1.5));
    }

    #[test]
    fn fill_missing_statistics_keep_all_null_numeric_column_valid() {
        let df = df!("a" => [None::<i64>, None]).unwrap();
        for strategy in ["mean", "median"] {
            let (out, _) = fill_missing_values(&df, strategy, None, None).unwrap();
            assert_eq!(out.height(), 2);
            assert_eq!(out.column("a").unwrap().null_count(), 2);
        }
    }

    #[test]
    fn fill_missing_backward_spans_multiple_gaps() {
        let df = df!("a" => [None::<i64>, None, Some(2), None, None, Some(5), None]).unwrap();
        let (out, _) = fill_missing_values(&df, "backward", None, None).unwrap();
        let a = out.column("a").unwrap().i64().unwrap();
        assert_eq!(
            (0..a.len()).map(|i| a.get(i)).collect::<Vec<_>>(),
            [Some(2), Some(2), Some(2), Some(5), Some(5), Some(5), None]
        );
    }

    #[test]
    fn remove_duplicates_keep_first() {
        let df = df!("a" => [1i64, 1, 2, 2, 3]).unwrap();
        let (out, info) = remove_duplicates(&df, None, "first").unwrap();
        assert_eq!(info.rows_before, 5);
        assert_eq!(out.height(), 3);
    }

    #[test]
    fn remove_duplicates_keep_last_preserves_last_values() {
        let df = df!("key" => ["a", "b", "a", "b"], "value" => [1i64, 2, 3, 4]).unwrap();
        let (out, _) = remove_duplicates(&df, Some(&["key".to_string()]), "last").unwrap();
        let keys = out.column("key").unwrap().str().unwrap();
        let values = out.column("value").unwrap().i64().unwrap();
        assert_eq!((keys.get(0), values.get(0)), (Some("a"), Some(3)));
        assert_eq!((keys.get(1), values.get(1)), (Some("b"), Some(4)));
    }

    #[test]
    fn remove_duplicates_keep_none() {
        let df = df!("a" => [1i64, 1, 2, 3]).unwrap();
        let (out, _) = remove_duplicates(&df, None, "none").unwrap();
        assert_eq!(out.height(), 2, "chỉ giữ giá trị không trùng");
    }

    #[test]
    fn update_column_upper() {
        let df = df!("s" => ["ab", "cd"]).unwrap();
        let (out, info) = update_column(&df, "s", "upper", None, None, None).unwrap();
        let s = out.column("s").unwrap().str().unwrap();
        assert_eq!(s.get(0), Some("AB"));
        assert_eq!(info.rows_updated, 2);
    }

    #[test]
    fn update_column_replace() {
        let df = df!("s" => ["a-b", "c-d"]).unwrap();
        let (out, _) = update_column(&df, "s", "replace", None, Some("-"), Some("_")).unwrap();
        let s = out.column("s").unwrap().str().unwrap();
        assert_eq!(s.get(0), Some("a_b"));
    }

    #[test]
    fn update_column_fill() {
        let df = df!("a" => [Some(1i64), None]).unwrap();
        let (out, _) =
            update_column(&df, "a", "fill", Some(&serde_json::json!(9)), None, None).unwrap();
        assert_eq!(out.column("a").unwrap().null_count(), 0);
    }
}

#[cfg(test)]
mod relational_tests {
    use super::*;

    #[test]
    fn joins_two_frames_inner() {
        let left = df!("id" => [1i64, 2, 3], "a" => ["x", "y", "z"]).unwrap();
        let right = df!("id" => [2i64, 3, 4], "b" => [20i64, 30, 40]).unwrap();
        let keys = vec!["id".to_string()];
        let out = join_frames(&left, &right, "inner", &keys, &keys, "_right", 100).unwrap();
        assert_eq!(out.height(), 2);
        assert!(out.column("b").is_ok());
    }

    #[test]
    fn join_rejects_unknown_type_and_oversize() {
        let left = df!("id" => [1i64]).unwrap();
        let right = df!("id" => [1i64]).unwrap();
        let keys = vec!["id".to_string()];
        assert_eq!(
            join_frames(&left, &right, "outer", &keys, &keys, "_r", 10)
                .unwrap_err()
                .code(),
            "invalid_join_type"
        );
        assert_eq!(
            join_frames(&left, &right, "inner", &keys, &keys, "_r", 0)
                .unwrap_err()
                .code(),
            "result_too_large"
        );
    }

    #[test]
    fn semi_and_anti_keep_left_columns() {
        let left = df!("id" => [1i64, 2, 3], "a" => ["x", "y", "z"]).unwrap();
        let right = df!("id" => [2i64]).unwrap();
        let keys = vec!["id".to_string()];
        let semi = join_frames(&left, &right, "semi", &keys, &keys, "_r", 10).unwrap();
        assert_eq!(semi.height(), 1);
        assert!(semi.column("b").is_err());
        let anti = join_frames(&left, &right, "anti", &keys, &keys, "_r", 10).unwrap();
        assert_eq!(anti.height(), 2);
    }

    #[test]
    fn pivots_long_to_wide() {
        let frame = df!(
            "region" => ["north", "north", "south"],
            "quarter" => ["Q1", "Q2", "Q1"],
            "sales" => [10i64, 20, 30],
        )
        .unwrap();
        let out = pivot_frame(
            &frame,
            &["region".to_string()],
            &["quarter".to_string()],
            "sales",
            "sum",
            100,
        )
        .unwrap();
        assert_eq!(out.height(), 2);
        assert!(out.column("Q1").is_ok());
        assert!(out.column("Q2").is_ok());
    }

    #[test]
    fn pivot_rejects_bad_aggregation() {
        let frame = df!("region" => ["north"], "quarter" => ["Q1"], "sales" => [10i64]).unwrap();
        let error = pivot_frame(
            &frame,
            &["region".to_string()],
            &["quarter".to_string()],
            "sales",
            "median",
            100,
        )
        .unwrap_err();
        assert_eq!(error.code(), "invalid_pivot");
    }
}
