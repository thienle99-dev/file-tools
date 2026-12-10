//! Shared MCP adapter surface: error codes and response envelopes.
//!
//! Every feature adapter answers with the same JSON shapes:
//!
//! - success: `{"success": true, ...}` or `{"success": true, "result": ...}`
//! - error:   `{"success": false, "error": "...", "code": "..."}`
//!
//! The public structure is fixed; these helpers only centralise how the `code`
//! is derived, so each tool group stops re-implementing the `code: message`
//! split and its own fallback.

use rmcp::handler::server::wrapper::Json;
use serde::Serialize;

/// `{"success": false, "error": error, "code": <prefix or fallback>}`.
///
/// The code is the part of a `code: message` error string before the first
/// colon; messages without a prefix use `fallback`.
pub(crate) fn error_response(error: &str, fallback: &str) -> serde_json::Value {
    let code = error
        .split_once(':')
        .map(|(code, _)| code)
        .unwrap_or(fallback);
    serde_json::json!({"success": false, "error": error, "code": code})
}

/// `{"success": true, "result": value}`.
pub(crate) fn ok_result<T: Serialize>(value: T) -> Json<serde_json::Value> {
    Json(serde_json::json!({"success": true, "result": value}))
}

/// Result envelope: `{"success": true, "result": ...}` or the coded error.
pub(crate) fn result_response<T: Serialize>(
    result: Result<T, String>,
    fallback: &str,
) -> Json<serde_json::Value> {
    match result {
        Ok(value) => ok_result(value),
        Err(error) => Json(error_response(&error, fallback)),
    }
}

/// Result envelope for the archive tool group.
pub(crate) fn archive_result<T: Serialize>(result: Result<T, String>) -> Json<serde_json::Value> {
    result_response(result, "validation_error")
}

/// Coded error for a typed error that already knows its own code.
pub(crate) fn coded_error(code: &str, error: impl std::fmt::Display) -> serde_json::Value {
    serde_json::json!({"success": false, "error": error.to_string(), "code": code})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_response_keeps_the_public_shape() {
        let value = error_response("not_found: missing", "io_error");
        assert_eq!(value["success"], false);
        assert_eq!(value["error"], "not_found: missing");
        assert_eq!(value["code"], "not_found");

        let fallback = error_response("no prefix here", "io_error");
        assert_eq!(fallback["code"], "io_error");
    }

    #[test]
    fn result_response_wraps_ok_and_err() {
        let ok = result_response(Ok(serde_json::json!({"rows": 2})), "io_error");
        assert_eq!(ok.0["success"], true);
        assert_eq!(ok.0["result"]["rows"], 2);

        let err = result_response::<serde_json::Value>(Err("bad: thing".into()), "io_error");
        assert_eq!(err.0["success"], false);
        assert_eq!(err.0["code"], "bad");
    }

    #[test]
    fn coded_error_uses_the_typed_code() {
        let value = coded_error("path_not_allowed", "path_not_allowed: outside root");
        assert_eq!(value["code"], "path_not_allowed");
        assert_eq!(value["error"], "path_not_allowed: outside root");
    }
}
