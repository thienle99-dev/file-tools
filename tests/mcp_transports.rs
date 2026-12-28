//! Integration test for the MCP stdio transport.
//!
//! Runs the real binary, talks over stdin/stdout via JSON-RPC, and confirms:
//! - `initialize` returns the project's own `serverInfo`, not rmcp's.
//! - `tools/list` lists exactly the registered tools.
//! - `tools/call` returns `structuredContent`.
//! - stdout carries only protocol data, logs go to stderr.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::{json, Value};
use zip::write::SimpleFileOptions;

struct HttpServer {
    child: std::process::Child,
    endpoint: String,
}

impl HttpServer {
    /// Reserve a loopback port and start the HTTP server.
    ///
    /// Returns `None` when the environment forbids binding (for example a
    /// restricted sandbox), so the HTTP test is skipped instead of failing on
    /// an environment limit. Any other bind error still panics.
    fn start(mode: &str) -> Option<Self> {
        let listener = match TcpListener::bind("127.0.0.1:0") {
            Ok(listener) => listener,
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                eprintln!("skipped: loopback TCP bind not permitted ({error})");
                return None;
            }
            Err(error) => panic!("reserve port: {error}"),
        };
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let child = Command::new(bin_path())
            .args([
                "--transport",
                "http",
                "--host",
                "127.0.0.1",
                "--port",
                &port.to_string(),
                "--tool-mode",
                mode,
                "--log-level",
                "error",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn HTTP server");
        Some(Self {
            child,
            endpoint: format!("http://127.0.0.1:{port}/mcp"),
        })
    }
}

impl Drop for HttpServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

async fn read_mcp_http_message(response: reqwest::Response) -> Value {
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    if content_type.starts_with("application/json") {
        return response.json().await.expect("JSON MCP response");
    }
    let body = response.text().await.expect("SSE MCP response body");
    let data = body
        .lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .find(|data| !data.is_empty())
        .expect("SSE response contains JSON-RPC data");
    serde_json::from_str(data).expect("valid JSON-RPC SSE message")
}

async fn initialize_http(client: &reqwest::Client, endpoint: &str) -> (String, Value) {
    let initialize = json!({
        "jsonrpc":"2.0",
        "id":1,
        "method":"initialize",
        "params":{
            "protocolVersion":"2025-11-25",
            "capabilities":{},
            "clientInfo":{"name":"http-test","version":"1.0"}
        }
    });
    let response = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match client
                .post(endpoint)
                .header("Content-Type", "application/json")
                .header("Accept", "application/json, text/event-stream")
                .json(&initialize)
                .send()
                .await
            {
                Ok(response) if response.status().is_success() => break response,
                Ok(response) => panic!("initialize failed: {}", response.status()),
                Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
            }
        }
    })
    .await
    .expect("HTTP server starts");
    let session_id = response
        .headers()
        .get("mcp-session-id")
        .expect("legacy MCP session header")
        .to_str()
        .unwrap()
        .to_owned();
    let result = read_mcp_http_message(response).await;
    (session_id, result)
}

#[tokio::test]
async fn streamable_http_serves_discovery_and_checks_origin() {
    let Some(server) = HttpServer::start("discovery") else {
        return;
    };
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let (session_id, initialize_result) = initialize_http(&client, &server.endpoint).await;
    assert_eq!(
        initialize_result["result"]["serverInfo"]["name"],
        "CSV Editor"
    );

    let session_request = |body: Value| {
        client
            .post(&server.endpoint)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .header("MCP-Protocol-Version", "2025-11-25")
            .header("Mcp-Session-Id", &session_id)
            .json(&body)
    };
    let notification = session_request(json!({
        "jsonrpc":"2.0",
        "method":"notifications/initialized"
    }))
    .send()
    .await
    .unwrap();
    assert_eq!(notification.status(), reqwest::StatusCode::ACCEPTED);

    let listed = session_request(json!({
        "jsonrpc":"2.0",
        "id":2,
        "method":"tools/list",
        "params":{}
    }))
    .send()
    .await
    .unwrap();
    assert_eq!(listed.status(), reqwest::StatusCode::OK);
    let listed = read_mcp_http_message(listed).await;
    let names = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(names, ["search_tools", "get_tool_schema", "execute_tool"]);

    let called = session_request(json!({
        "jsonrpc":"2.0",
        "id":3,
        "method":"tools/call",
        "params":{"name":"search_tools","arguments":{"query":"load_csv"}}
    }))
    .send()
    .await
    .unwrap();
    let called = read_mcp_http_message(called).await;
    assert_eq!(
        called["result"]["structuredContent"]["results"][0]["name"],
        "load_csv"
    );

    let forbidden_origin = client
        .post(&server.endpoint)
        .header("Content-Type", "application/json")
        .header("Origin", "https://untrusted.example")
        .json(&json!({"jsonrpc":"2.0","id":4,"method":"tools/list"}))
        .send()
        .await
        .unwrap();
    assert_eq!(forbidden_origin.status(), reqwest::StatusCode::FORBIDDEN);

    let forbidden_host = client
        .post(&server.endpoint)
        .header("Host", "attacker.invalid")
        .header("Content-Type", "application/json")
        .json(&json!({"jsonrpc":"2.0","id":6,"method":"tools/list"}))
        .send()
        .await
        .unwrap();
    assert_eq!(forbidden_host.status(), reqwest::StatusCode::FORBIDDEN);

    let Some(full_server) = HttpServer::start("full") else {
        return;
    };
    let (full_session_id, _) = initialize_http(&client, &full_server.endpoint).await;
    let full_list = client
        .post(&full_server.endpoint)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .header("MCP-Protocol-Version", "2025-11-25")
        .header("Mcp-Session-Id", full_session_id)
        .json(&json!({"jsonrpc":"2.0","id":5,"method":"tools/list","params":{}}))
        .send()
        .await
        .unwrap();
    let full_tools = read_mcp_http_message(full_list).await["result"]["tools"]
        .as_array()
        .unwrap()
        .to_vec();
    assert!(full_tools.len() > 200);
    assert!(full_tools.iter().any(|tool| tool["name"] == "load_csv"));
}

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
        Self::start_mode("full")
    }

    fn start_discovery() -> Self {
        Self::start_mode("discovery")
    }

    fn start_mode(mode: &str) -> Self {
        let mut child = Command::new(bin_path())
            .args([
                "--transport",
                "stdio",
                "--tool-mode",
                mode,
                "--log-level",
                "error",
            ])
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

    fn call(&mut self, id: u64, name: &str, arguments: Value) -> Value {
        self.send(json!({
            "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": name, "arguments": arguments}
        }));
        self.recv()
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

#[test]
fn discovery_mode_exposes_only_meta_tools_and_dispatches_registered_tool() {
    let mut s = Server::start_discovery();
    s.initialize();
    s.send(json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}));
    let listed = s.recv();
    let names = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect::<Vec<_>>();
    let mut names = names;
    names.sort();
    assert_eq!(
        names,
        [
            "execute_tool",
            "get_tool_examples",
            "get_tool_schema",
            "list_tool_groups",
            "search_tools"
        ]
    );
    let found = s.call(3, "search_tools", json!({"query":"load csv"}));
    assert!(found["result"]["structuredContent"]["results"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["name"] == "load_csv"));
    let exact = s.call(32, "search_tools", json!({"query":"load_csv"}));
    assert_eq!(
        exact["result"]["structuredContent"]["results"][0]["name"],
        "load_csv"
    );
    let bounded = s.call(30, "search_tools", json!({"query":"data","limit":99}));
    assert!(
        bounded["result"]["structuredContent"]["results"]
            .as_array()
            .unwrap()
            .len()
            <= 10
    );
    let invalid_group = s.call(
        31,
        "search_tools",
        json!({"query":"load","group":"missing"}),
    );
    assert_eq!(invalid_group["error"]["code"], -32602);
    let schema = s.call(4, "get_tool_schema", json!({"name":"health_check"}));
    assert!(schema["result"]["structuredContent"]["input_schema"].is_object());
    let executed = s.call(
        5,
        "execute_tool",
        json!({"name":"health_check","arguments":{}}),
    );
    assert_eq!(executed["result"]["structuredContent"]["status"], "healthy");
    let recursive = s.call(
        6,
        "execute_tool",
        json!({"name":"execute_tool","arguments":{}}),
    );
    assert_eq!(recursive["error"]["code"], -32602);
    let invalid_arguments = s.call(
        7,
        "execute_tool",
        json!({"name":"close_session","arguments":{}}),
    );
    assert_eq!(invalid_arguments["result"]["isError"], true);

    // Multiple discovery operations may be in flight at once against the
    // shared immutable registry.
    for id in 40..48 {
        let (name, arguments) = if id % 2 == 0 {
            ("search_tools", json!({"query":"load csv","limit":5}))
        } else {
            ("get_tool_schema", json!({"name":"health_check"}))
        };
        s.send(json!({
            "jsonrpc":"2.0",
            "id":id,
            "method":"tools/call",
            "params":{"name":name,"arguments":arguments}
        }));
    }
    let mut completed_ids = (0..8)
        .map(|_| s.recv()["id"].as_u64().unwrap())
        .collect::<Vec<_>>();
    completed_ids.sort_unstable();
    assert_eq!(completed_ids, (40..48).collect::<Vec<_>>());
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
        "read_yaml",
        "patch_yaml",
        "read_toml",
        "patch_toml",
        "get_memory_usage",
        "get_session_resources",
        "get_server_metrics",
        "inspect_workbook_features",
        "preview_excel_changes",
        "check_excel_fidelity",
        "save_excel_preserving_format",
        "excel_range_to_session",
        "session_to_excel_range",
        "combine_excel_sheets",
        "combine_excel_files",
        "split_excel_by_column",
        "query_sql",
        "concat_sessions",
        "unpivot_table",
        "transpose_data",
        "split_session",
        "insert_rows",
        "update_rows",
        "delete_rows",
        "upsert_rows",
        "list_report_pages",
        "get_report_page",
        "rename_report_page",
        "reorder_report_pages",
        "duplicate_report_page",
        "delete_report_page",
        "list_report_visuals",
        "get_visual_info",
        "get_visual_fields",
        "get_visual_position",
        "set_visual_position",
        "resize_visual",
        "create_visual",
        "delete_visual",
        "duplicate_visual",
        "copy_visual_to_page",
        "change_visual_type",
        "set_visual_fields",
        "set_visual_sort",
        "set_visual_visibility",
        "set_visual_z_order",
        "group_visuals",
        "ungroup_visuals",
        "lock_visuals",
        "update_visual_title",
        "update_visual_properties",
        "get_visual_format",
        "set_visual_format",
        "copy_visual_format",
        "reset_visual_format",
        "set_visual_colors",
        "set_visual_background",
        "set_visual_border",
        "set_visual_labels",
        "set_visual_axes",
        "set_visual_legend",
        "set_visual_tooltip",
        "batch_format_visuals",
        "get_report_filters",
        "update_report_filters",
        "get_report_theme",
        "set_report_theme",
        "list_report_bookmarks",
        "get_report_dependencies",
        "powerbi_dax_explainer",
        "powerbi_dax_reviewer",
        "powerbi_dax_optimizer",
        "powerbi_dax_generator",
        "powerbi_dax_dependency",
        "powerbi_dax_to_sql",
        "powerbi_dax_query_runner",
        "powerbi_dax_test_generator",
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
    let registrations = file_tools::features::registrations();
    for (name, feature) in [
        ("load_csv", "csv"),
        ("load_excel", "excel"),
        ("read_json", "structured"),
        ("read_yaml", "structured"),
        ("read_toml", "structured"),
        ("get_memory_usage", "csv"),
        ("get_server_metrics", "csv"),
        ("get_session_resources", "csv"),
        ("inspect_workbook_features", "excel"),
        ("preview_excel_changes", "excel"),
        ("check_excel_fidelity", "excel"),
        ("save_excel_preserving_format", "excel"),
        ("excel_range_to_session", "excel"),
        ("session_to_excel_range", "excel"),
        ("combine_excel_sheets", "excel"),
        ("combine_excel_files", "excel"),
        ("split_excel_by_column", "excel"),
        ("query_sql", "csv"),
        ("concat_sessions", "csv"),
        ("unpivot_table", "csv"),
        ("transpose_data", "csv"),
        ("split_session", "csv"),
        ("insert_rows", "csv"),
        ("update_rows", "csv"),
        ("delete_rows", "csv"),
        ("upsert_rows", "csv"),
        ("read_file", "filesystem"),
        ("append_text_file", "text"),
        ("pdf_info", "pdf"),
        ("load_pbix", "pbix"),
        ("powerbi_model_explorer", "powerbi_model"),
        ("powerbi_dax_explainer", "powerbi_model"),
        ("list_report_pages", "report"),
    ] {
        assert!(
            registrations
                .iter()
                .any(|registration| registration.name == name && registration.feature == feature),
            "{name} should be registered under {feature}"
        );
    }
    let mut startup_names = registrations
        .into_iter()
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
fn powerbi_model_tools_cover_model_analysis_documentation_and_diff() {
    let temp = tempfile::tempdir().unwrap();
    let model_path = temp.path().join("model.bim");
    let changed_path = temp.path().join("changed.bim");
    let dictionary_path = temp.path().join("dictionary.md");
    std::fs::write(
        &model_path,
        r#"{"model":{"tables":[{"name":"Sales","columns":[{"name":"Amount","dataType":"double"},{"name":"AMOUNT","dataType":"string"}],"measures":[{"name":"Total","expression":"SUM(Sales[Amount])"}]}],"relationships":[]}}"#,
    )
    .unwrap();
    std::fs::write(
        &changed_path,
        r#"{"model":{"tables":[{"name":"Sales","columns":[{"name":"Amount","dataType":"double"}],"measures":[{"name":"Total","expression":"SUM(Sales[Amount])"}]}],"relationships":[]}}"#,
    )
    .unwrap();

    let mut server = Server::start();
    server.initialize();
    let explorer = server.call(
        40,
        "powerbi_model_explorer",
        json!({"model_path": model_path}),
    );
    assert_eq!(explorer["result"]["structuredContent"]["success"], true);
    assert_eq!(
        explorer["result"]["structuredContent"]["result"]["tables"][0]["name"],
        "Sales"
    );

    let relationships = server.call(
        41,
        "powerbi_relationship_analyzer",
        json!({"model_path": model_path}),
    );
    assert_eq!(
        relationships["result"]["structuredContent"]["result"]["disconnected_tables"][0]["name"],
        "Sales"
    );

    let measures = server.call(
        42,
        "powerbi_measure_analyzer",
        json!({"model_path": model_path}),
    );
    assert_eq!(
        measures["result"]["structuredContent"]["result"]["measures"][0]["usage"],
        "unknown"
    );

    let document = server.call(
        43,
        "powerbi_model_documenter",
        json!({"model_path": model_path, "output_path": dictionary_path}),
    );
    assert_eq!(document["result"]["structuredContent"]["success"], true);
    assert!(std::fs::read_to_string(&dictionary_path)
        .unwrap()
        .contains("Sales["));

    let lint = server.call(
        44,
        "powerbi_model_linter",
        json!({"model_path": model_path}),
    );
    let findings = lint["result"]["structuredContent"]["result"]["findings"]
        .as_array()
        .unwrap();
    assert!(findings
        .iter()
        .any(|finding| finding["rule"] == "disconnected_table"));
    assert!(findings
        .iter()
        .any(|finding| finding["rule"] == "duplicate_column_name"));

    let diff = server.call(
        45,
        "powerbi_model_diff",
        json!({"left_path": model_path, "right_path": changed_path}),
    );
    let changes = diff["result"]["structuredContent"]["result"]["changes"]
        .as_array()
        .unwrap();
    assert!(!changes.is_empty());

    let explain = server.call(
        46,
        "powerbi_dax_explainer",
        json!({"model_path": model_path, "measure": "Total"}),
    );
    assert_eq!(
        explain["result"]["structuredContent"]["result"]["measures"][0]["measure"], "Total",
        "response={explain}"
    );

    let review = server.call(
        47,
        "powerbi_dax_reviewer",
        json!({"model_path": model_path, "measure": "Total"}),
    );
    assert!(
        review["result"]["structuredContent"]["result"]["findings"].is_array(),
        "response={review}"
    );

    let optimize = server.call(
        48,
        "powerbi_dax_optimizer",
        json!({"model_path": model_path, "measure": "Total"}),
    );
    assert!(
        optimize["result"]["structuredContent"]["result"]["suggestions"].is_array(),
        "response={optimize}"
    );

    let generated = server.call(
        49,
        "powerbi_dax_generator",
        json!({
            "model_path": model_path,
            "business_requirement": "Total Amount",
            "operation": "SUM",
            "table": "Sales",
            "column": "Amount",
            "measure_name": "Revenue"
        }),
    );
    assert_eq!(
        generated["result"]["structuredContent"]["result"]["expression"], "SUM('Sales'[Amount])",
        "response={generated}"
    );

    let dependencies = server.call(
        50,
        "powerbi_dax_dependency",
        json!({"model_path": model_path}),
    );
    assert_eq!(
        dependencies["result"]["structuredContent"]["result"]["nodes"][0], "Sales[Total]",
        "response={dependencies}"
    );

    let sql = server.call(
        51,
        "powerbi_dax_to_sql",
        json!({"expression": "SUM('Sales'[Amount])"}),
    );
    assert_eq!(
        sql["result"]["structuredContent"]["supported"], true,
        "response={sql}"
    );

    let query_runner = server.call(
        52,
        "powerbi_dax_query_runner",
        json!({"dataset_id": "invalid", "query": "EVALUATE ROW(\"x\", 1)"}),
    );
    assert_eq!(
        query_runner["result"]["structuredContent"]["error"], "invalid_dataset_id: expected a UUID",
        "invalid ID must be rejected before credentials or network access: {query_runner}"
    );

    let test_cases = server.call(
        53,
        "powerbi_dax_test_generator",
        json!({"model_path": model_path, "measure": "Total"}),
    );
    assert_eq!(
        test_cases["result"]["structuredContent"]["result"]["test_cases"][0]["tests"]
            .as_array()
            .unwrap()
            .len(),
        3,
        "response={test_cases}"
    );
}

#[test]
fn report_layout_tools_read_and_update_loaded_pbix_over_stdio() {
    let temp = tempfile::tempdir().expect("tempdir");
    let pbix_path = temp.path().join("report.pbix");
    let file = std::fs::File::create(&pbix_path).expect("create fixture");
    let mut archive = zip::ZipWriter::new(file);
    let options = SimpleFileOptions::default();
    for (name, contents) in [
        ("[Content_Types].xml", "<Types/>"),
        ("Version", "1"),
        ("DataModel", "opaque"),
    ] {
        archive.start_file(name, options).unwrap();
        archive.write_all(contents.as_bytes()).unwrap();
    }
    let layout = json!({
        "id": 0,
        "filters": "[]",
        "sections": [{
            "name": "ReportSection1",
            "displayName": "Overview",
            "ordinal": 0,
            "filters": "[]",
            "visualContainers": [],
            "config": "{}"
        }],
        "config": "{}"
    });
    let mut layout_bytes = vec![0xff, 0xfe];
    for unit in serde_json::to_string(&layout).unwrap().encode_utf16() {
        layout_bytes.extend_from_slice(&unit.to_le_bytes());
    }
    archive.start_file("Report/Layout", options).unwrap();
    archive.write_all(&layout_bytes).unwrap();
    archive.finish().unwrap();

    let mut server = Server::start();
    server.initialize();
    let loaded = server.call(10, "load_pbix", json!({"path": pbix_path}));
    let session_id = loaded["result"]["structuredContent"]["result"]["session_id"]
        .as_str()
        .unwrap_or_else(|| panic!("load failed: {loaded}"))
        .to_string();

    let listed = server.call(11, "list_report_pages", json!({"session_id": session_id}));
    let result = &listed["result"]["structuredContent"]["result"];
    assert_eq!(result["count"], 1, "response={listed}");
    assert_eq!(result["pages"][0]["display_name"], "Overview");

    let renamed = server.call(
        12,
        "rename_report_page",
        json!({"session_id": session_id, "page": "Overview", "display_name": "Summary", "dry_run": false}),
    );
    assert_eq!(
        renamed["result"]["structuredContent"]["success"], true,
        "response={renamed}"
    );

    let listed_after = server.call(13, "list_report_pages", json!({"session_id": session_id}));
    let pages = &listed_after["result"]["structuredContent"]["result"]["pages"];
    assert_eq!(
        pages[0]["display_name"], "Summary",
        "response={listed_after}"
    );

    let template = json!({
        "x": 10, "y": 20, "z": 1, "width": 240, "height": 120,
        "config": "{\"name\":\"template\",\"layouts\":[{\"position\":{\"x\":10,\"y\":20,\"z\":1,\"width\":240,\"height\":120}}],\"singleVisual\":{\"visualType\":\"card\",\"projections\":{}}}",
        "query": "{}", "filters": "[]"
    });
    let created = server.call(
        14,
        "create_visual",
        json!({
            "session_id": session_id, "page": "Summary", "template": template,
            "name": "card_one", "dry_run": false
        }),
    );
    assert_eq!(
        created["result"]["structuredContent"]["success"], true,
        "response={created}"
    );

    let duplicated = server.call(
        15,
        "duplicate_visual",
        json!({
            "session_id": session_id, "page": "Summary", "visual": "card_one",
            "new_name": "card_two", "dry_run": false
        }),
    );
    assert_eq!(
        duplicated["result"]["structuredContent"]["success"], true,
        "response={duplicated}"
    );

    let visibility = server.call(
        16,
        "set_visual_visibility",
        json!({
            "session_id": session_id, "page": "Summary", "visual": "card_two",
            "visible": false, "dry_run": false
        }),
    );
    assert_eq!(
        visibility["result"]["structuredContent"]["success"], true,
        "response={visibility}"
    );

    let deleted = server.call(
        17,
        "delete_visual",
        json!({
            "session_id": session_id, "page": "Summary", "visual": "card_two", "dry_run": false
        }),
    );
    assert_eq!(
        deleted["result"]["structuredContent"]["success"], true,
        "response={deleted}"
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
        .args([
            "--transport",
            "stdio",
            "--tool-mode",
            "full",
            "--log-level",
            "error",
        ])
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

#[test]
fn stdout_carries_only_protocol_data_at_debug_log_level() {
    // Debug logging is the noisiest setting; every stdout line must still be a
    // JSON-RPC message, because a log line there would corrupt the transport.
    let mut child = Command::new(bin_path())
        .args([
            "--transport",
            "stdio",
            "--tool-mode",
            "full",
            "--log-level",
            "debug",
        ])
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

    let mut seen_health = false;
    for _ in 0..8 {
        let mut line = String::new();
        if stdout.read_line(&mut line).unwrap() == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let message: Value = serde_json::from_str(trimmed)
            .unwrap_or_else(|e| panic!("stdout line is not JSON-RPC: {e}\n{trimmed}"));
        assert_eq!(message["jsonrpc"], "2.0", "line={trimmed}");
        if message.get("id").and_then(Value::as_u64) == Some(2) {
            seen_health = true;
            break;
        }
    }
    assert!(seen_health, "health_check response never arrived on stdout");

    let _ = child.kill();
    let _ = child.wait();
}
