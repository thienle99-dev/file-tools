//! Deterministic replay for the versioned CSV history operation log.

use polars::prelude::DataFrame;
use serde_json::Value;

use crate::features::csv::engine::{expressions, transformations as tf};
use crate::features::csv::service::ServiceError;

use super::checkpoint::PersistedOperation;

fn field<'a>(value: &'a Value, name: &str) -> Result<&'a Value, ServiceError> {
    value
        .get(name)
        .ok_or_else(|| ServiceError::Engine(format!("operation_log_missing_argument: {name}")))
}

fn string(value: &Value, name: &str) -> Result<String, ServiceError> {
    field(value, name)?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| ServiceError::Engine(format!("operation_log_invalid_argument: {name}")))
}

fn strings(value: &Value, name: &str) -> Result<Vec<String>, ServiceError> {
    serde_json::from_value(field(value, name)?.clone())
        .map_err(|e| ServiceError::Engine(format!("operation_log_invalid_argument: {name}: {e}")))
}

/// Replay a supported operation. Unknown versions or operation types make the
/// containing session unrecoverable; startup must skip it rather than guess.
pub fn replay(frame: &DataFrame, payload: &PersistedOperation) -> Result<DataFrame, ServiceError> {
    if payload.version != 1 {
        return Err(ServiceError::Engine(format!(
            "unsupported_operation_log_version: {}",
            payload.version
        )));
    }
    let args = &payload.arguments;
    match payload.name.as_str() {
        "filter" => {
            let conditions: Vec<(String, String, Option<Value>)> =
                serde_json::from_value(field(args, "conditions")?.clone())
                    .map_err(|e| ServiceError::Engine(format!("invalid filter log: {e}")))?;
            tf::filter_rows(frame, &conditions, &string(args, "mode")?)
        }
        "sort" => {
            let specs: Vec<(String, bool)> = serde_json::from_value(field(args, "specs")?.clone())
                .map_err(|e| ServiceError::Engine(format!("invalid sort log: {e}")))?;
            tf::sort_data(frame, &specs)
        }
        "select" => tf::select_columns(frame, &strings(args, "columns")?),
        "rename" => {
            let mapping = serde_json::from_value(field(args, "mapping")?.clone())
                .map_err(|e| ServiceError::Engine(format!("invalid rename log: {e}")))?;
            tf::rename_columns(frame, &mapping)
        }
        "remove_column" => tf::remove_columns(frame, &strings(args, "columns")?),
        "add_column" => {
            let name = string(args, "column")?;
            if let Some(formula) = args.get("formula").and_then(Value::as_str) {
                let columns: Vec<String> = frame
                    .get_column_names()
                    .iter()
                    .map(|name| name.to_string())
                    .collect();
                let expr = expressions::compile_formula(formula, &columns)
                    .map_err(|e| ServiceError::UnsupportedExpression(e.to_string()))?;
                tf::add_formula_column(frame, &name, expr)
            } else {
                tf::add_constant_column(frame, &name, field(args, "value")?)
            }
        }
        "group_by" => {
            let group_by = strings(args, "group_by")?;
            let aggs = serde_json::from_value(field(args, "aggregations")?.clone())
                .map_err(|e| ServiceError::Engine(format!("invalid group_by log: {e}")))?;
            tf::group_by_aggregate(frame, &group_by, &aggs)
        }
        "change_type" => tf::change_column_type(
            frame,
            &string(args, "column")?,
            &string(args, "dtype")?,
            &string(args, "errors")?,
        )
        .map(|(frame, _)| frame),
        "fill_missing" => {
            let strategy = string(args, "strategy")?;
            let value = args.get("value").filter(|v| !v.is_null());
            let columns: Option<Vec<String>> = args
                .get("columns")
                .filter(|v| !v.is_null())
                .map(|v| serde_json::from_value(v.clone()))
                .transpose()
                .map_err(|e| ServiceError::Engine(format!("invalid fill log: {e}")))?;
            tf::fill_missing_values(frame, &strategy, value, columns.as_deref())
                .map(|(frame, _)| frame)
        }
        "remove_duplicates" => {
            let subset: Option<Vec<String>> = args
                .get("subset")
                .filter(|v| !v.is_null())
                .map(|v| serde_json::from_value(v.clone()))
                .transpose()
                .map_err(|e| ServiceError::Engine(format!("invalid dedupe log: {e}")))?;
            tf::remove_duplicates(frame, subset.as_deref(), &string(args, "keep")?)
                .map(|(frame, _)| frame)
        }
        "update_column" => {
            let value = args.get("value").filter(|v| !v.is_null());
            let pattern = args.get("pattern").and_then(Value::as_str);
            let replacement = args.get("replacement").and_then(Value::as_str);
            tf::update_column(
                frame,
                &string(args, "column")?,
                &string(args, "operation")?,
                value,
                pattern,
                replacement,
            )
            .map(|(frame, _)| frame)
        }
        other => Err(ServiceError::Engine(format!(
            "unsupported_operation_log: {other}"
        ))),
    }
}

/// Build a versioned operation record from already normalized tool arguments.
pub fn record(name: &str, arguments: Value) -> PersistedOperation {
    PersistedOperation {
        version: 1,
        name: name.to_string(),
        arguments,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use polars::prelude::*;
    use serde_json::json;

    #[test]
    fn filter_operation_replays_from_normalized_arguments() {
        let input = df!("v" => [1i64, 2, 3]).unwrap();
        let payload = record(
            "filter",
            json!({
                "conditions": [["v", ">", 1]],
                "mode": "and"
            }),
        );
        let output = replay(&input, &payload).unwrap();
        assert_eq!(
            output
                .column("v")
                .unwrap()
                .i64()
                .unwrap()
                .into_no_null_iter()
                .collect::<Vec<_>>(),
            vec![2, 3]
        );
    }

    #[test]
    fn every_csv_mutation_log_variant_replays() {
        let input = df!(
            "group" => ["b", "a", "a"],
            "value" => [2i64, 1, 1],
            "name" => ["two", "one", "one"]
        )
        .unwrap();
        let cases = [
            record(
                "filter",
                json!({"conditions": [["value", ">", 1]], "mode": "and"}),
            ),
            record(
                "sort",
                json!({"specs": [["group", true], ["value", false]]}),
            ),
            record("select", json!({"columns": ["name", "value"]})),
            record("rename", json!({"mapping": {"group": "cohort"}})),
            record("remove_column", json!({"columns": ["name"]})),
            record("add_column", json!({"column": "constant", "value": 7})),
            record(
                "add_column",
                json!({"column": "double", "formula": "value * 2"}),
            ),
            record(
                "group_by",
                json!({"group_by": ["group"], "aggregations": {"value": "sum"}}),
            ),
            record(
                "change_type",
                json!({"column": "value", "dtype": "float", "errors": "coerce"}),
            ),
            record(
                "fill_missing",
                json!({"strategy": "drop", "value": null, "columns": null}),
            ),
            record(
                "remove_duplicates",
                json!({"subset": ["group", "value"], "keep": "first"}),
            ),
            record(
                "update_column",
                json!({"column": "name", "operation": "upper", "value": null, "pattern": null, "replacement": null}),
            ),
        ];

        for payload in cases {
            replay(&input, &payload).unwrap_or_else(|error| {
                panic!("operation log {} did not replay: {error}", payload.name)
            });
        }

        let missing = df!("value" => [Some(1i64), None, Some(3)]).unwrap();
        let backward = record(
            "fill_missing",
            json!({"strategy": "backward", "value": null, "columns": ["value"]}),
        );
        let filled = replay(&missing, &backward).unwrap();
        assert_eq!(
            filled.column("value").unwrap().i64().unwrap().get(1),
            Some(3)
        );
    }
}
