//! Integration test for the MCP stdio transport.
//!
//! Runs the real binary, talks over stdin/stdout via JSON-RPC, and confirms:
//! - `initialize` returns the project's own `serverInfo`, not rmcp's.
//! - `tools/list` lists exactly the registered tools.
//! - `tools/call` returns `structuredContent`.
//! - stdout carries only protocol data, logs go to stderr.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{json, Value};

fn bin_path() -> std::path::PathBuf {
    // target/debug/file-tools, in the same directory as the test binary.
    let mut p = std::env::current_exe().expect("current_exe");
    p.pop(); // deps
    if p.ends_with("deps") {
        p.pop();
    }
    p.join("file-tools")
}

struct Server {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    stdout: BufReader<std::process::ChildStdout>,
}

impl Server {
    fn start() -> Self {
        let mut child = Command::new(bin_path())
            .args(["--transport", "stdio", "--log-level", "error"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn server");
        let stdin = child.stdin.take().expect("stdin");
        let stdout = BufReader::new(child.stdout.take().expect("stdout"));
        Self {
            child,
            stdin,
            stdout,
        }
    }

    fn send(&mut self, msg: Value) {
        writeln!(self.stdin, "{msg}").expect("write");
        self.stdin.flush().expect("flush");
    }

    fn recv(&mut self) -> Value {
        let mut line = String::new();
        self.stdout.read_line(&mut line).expect("read");
        serde_json::from_str(&line).unwrap_or_else(|e| panic!("JSON không hợp lệ: {e}\n{line}"))
    }

    fn initialize(&mut self) -> Value {
        self.send(json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {
                "protocolVersion": "2026-07-28",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "1.0"}
            }
        }));
        let init = self.recv();
        self.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized", "params": {}}));
        init
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn initialize_reports_project_identity() {
    let mut s = Server::start();
    let init = s.initialize();
    let info = &init["result"]["serverInfo"];
    assert_eq!(info["name"], "CSV Editor", "init={init}");
    assert_eq!(info["version"], env!("CARGO_PKG_VERSION"));
    assert!(init["result"]["capabilities"]["resources"].is_null());
    assert!(init["result"]["capabilities"]["prompts"].is_null());
}

#[test]
fn tools_list_contains_registered_tools() {
    let mut s = Server::start();
    s.initialize();
    s.send(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}}));
    let res = s.recv();
    let names: Vec<String> = res["result"]["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .map(|t| t["name"].as_str().unwrap_or_default().to_string())
        .collect();
    assert!(
        names.contains(&"health_check".to_string()),
        "names={names:?}"
    );
    assert!(
        names.contains(&"get_server_info".to_string()),
        "names={names:?}"
    );
    for name in [
        "get_statistics",
        "get_column_statistics",
        "get_correlation_matrix",
        "get_value_counts",
        "detect_outliers",
        "validate_schema",
        "check_data_quality",
        "find_anomalies",
        "read_json",
        "query_json",
        "patch_json",
        "validate_json",
        "format_json",
        "diff_json",
        "read_xml",
        "patch_xml",
    ] {
        assert!(
            names.iter().any(|registered| registered == name),
            "missing {name}: {names:?}"
        );
    }
    let anomaly_schema = res["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "find_anomalies")
        .unwrap()["inputSchema"]
        .clone();
    assert!(
        anomaly_schema["properties"]["sensitivity"].is_object(),
        "schema={anomaly_schema}"
    );
    assert!(anomaly_schema["properties"]["methods"]["items"]["type"] == "string");

    s.send(json!({
        "jsonrpc": "2.0", "id": 3, "method": "tools/call",
        "params": {"name": "get_server_info", "arguments": {}}
    }));
    let info = s.recv();
    let mut advertised = info["result"]["structuredContent"]["capabilities"]
        .as_array()
        .expect("capabilities list")
        .iter()
        .map(|value| value.as_str().unwrap().to_string())
        .collect::<Vec<_>>();
    let mut registered = names;
    advertised.sort();
    registered.sort();
    assert_eq!(advertised, registered, "capabilities must match tools/list");
    let mut startup_names = file_tools::features::csv::registrations()
        .into_iter()
        .chain(file_tools::features::excel::registrations())
        .map(|registration| registration.name)
        .collect::<Vec<_>>();
    let mut listed_names = registered.clone();
    startup_names.sort();
    listed_names.sort();
    assert_eq!(
        startup_names, listed_names,
        "startup duplicate-check registry must match tools/list"
    );
}

#[test]
fn health_check_returns_structured_content() {
    let mut s = Server::start();
    s.initialize();
    s.send(json!({
        "jsonrpc": "2.0", "id": 3, "method": "tools/call",
        "params": {"name": "health_check", "arguments": {}}
    }));
    let res = s.recv();
    let structured = &res["result"]["structuredContent"];
    assert_eq!(structured["success"], true, "res={res}");
    assert_eq!(structured["status"], "healthy");
    assert_eq!(structured["max_sessions"], 100);
    assert_eq!(structured["session_ttl_minutes"], 60);
}

#[test]
fn server_info_returns_structured_content() {
    let mut s = Server::start();
    s.initialize();
    s.send(json!({
        "jsonrpc": "2.0", "id": 4, "method": "tools/call",
        "params": {"name": "get_server_info", "arguments": {}}
    }));
    let res = s.recv();
    let structured = &res["result"]["structuredContent"];
    assert_eq!(structured["name"], "CSV Editor", "res={res}");
    assert_eq!(structured["max_file_size_mb"], 1024);
    let supported_formats = structured["supported_formats"].as_array().unwrap();
    assert_eq!(supported_formats.len(), 9);
    assert!(supported_formats.iter().any(|format| format == "pbix"));
    assert!(structured["capabilities"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "get_server_info"));
}

#[test]
fn config_env_is_honoured() {
    let mut child = Command::new(bin_path())
        .args(["--transport", "stdio", "--log-level", "error"])
        .env("CSV_MAX_SESSIONS", "3")
        .env("CSV_SESSION_TIMEOUT", "2")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    let mut stdin = child.stdin.take().expect("stdin");
    let mut stdout = BufReader::new(child.stdout.take().expect("stdout"));

    writeln!(
        stdin,
        "{}",
        json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {"protocolVersion": "2026-07-28", "capabilities": {},
                       "clientInfo": {"name": "test", "version": "1.0"}}
        })
    )
    .unwrap();
    stdin.flush().unwrap();
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();

    writeln!(
        stdin,
        "{}",
        json!({"jsonrpc": "2.0", "method": "notifications/initialized", "params": {}})
    )
    .unwrap();
    writeln!(
        stdin,
        "{}",
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
               "params": {"name": "health_check", "arguments": {}}})
    )
    .unwrap();
    stdin.flush().unwrap();

    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    let res: Value = serde_json::from_str(&line).expect("JSON");
    let structured = &res["result"]["structuredContent"];
    assert_eq!(structured["max_sessions"], 3, "res={res}");
    assert_eq!(structured["session_ttl_minutes"], 2, "res={res}");

    let _ = child.kill();
    let _ = child.wait();
}
