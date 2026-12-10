//! Polars value to JSON conversion shared by the CSV and Excel features.

use polars::prelude::AnyValue;
use serde_json::Value as J;

/// Converts one Polars cell value into a JSON value.
///
/// Non-finite floats become `null`; values without a direct JSON mapping fall
/// back to their display string.
pub(crate) fn any_to_json(v: AnyValue<'_>) -> serde_json::Value {
    match v {
        AnyValue::Null => J::Null,
        AnyValue::Boolean(b) => J::Bool(b),
        AnyValue::Int8(i) => J::from(i),
        AnyValue::Int16(i) => J::from(i),
        AnyValue::Int32(i) => J::from(i),
        AnyValue::Int64(i) => J::from(i),
        AnyValue::UInt8(i) => J::from(i),
        AnyValue::UInt16(i) => J::from(i),
        AnyValue::UInt32(i) => J::from(i),
        AnyValue::UInt64(i) => J::from(i),
        AnyValue::Float32(f) => finite_or_null(f as f64),
        AnyValue::Float64(f) => finite_or_null(f),
        AnyValue::String(s) => J::String(s.to_string()),
        AnyValue::StringOwned(s) => J::String(s.to_string()),
        other => J::String(format!("{other}")),
    }
}

fn finite_or_null(f: f64) -> serde_json::Value {
    if f.is_finite() {
        serde_json::Number::from_f64(f)
            .map(serde_json::Value::Number)
            .unwrap_or(serde_json::Value::Null)
    } else {
        serde_json::Value::Null
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_scalars_and_non_finite_floats() {
        assert_eq!(any_to_json(AnyValue::Int64(7)), serde_json::json!(7));
        assert_eq!(any_to_json(AnyValue::Null), serde_json::Value::Null);
        assert_eq!(
            any_to_json(AnyValue::Float64(f64::NAN)),
            serde_json::Value::Null
        );
        assert_eq!(any_to_json(AnyValue::String("x")), serde_json::json!("x"));
    }
}
