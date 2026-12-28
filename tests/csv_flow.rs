//! Integration test for the CSV flow over MCP stdio.
//!
//! Runs the real binary, talks JSON-RPC, and confirms the key Phase 1
//! behaviors: load, filter, sort, group, undo/redo, save, close, plus the
//! error cases.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use polars::prelude::{ParquetReader, SerReader};
use serde_json::{json, Value};

/// Bind a loopback listener for the URL-serving tests.
///
/// Returns `None` when the environment forbids binding (for example a
/// restricted sandbox), so the network half of a test is skipped instead of
/// failing on an environment limit. Any other bind error still panics.
fn bind_loopback() -> Option<std::net::TcpListener> {
    match std::net::TcpListener::bind("127.0.0.1:0") {
        Ok(listener) => Some(listener),
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
            eprintln!("skipped: loopback TCP bind not permitted ({error})");
            None
        }
        Err(error) => panic!("bind: {error}"),
    }
}

struct Server {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

fn bin_path() -> std::path::PathBuf {
    let mut p = std::env::current_exe().expect("current_exe");
    p.pop();
    if p.ends_with("deps") {
        p.pop();
    }
    p.join("file-tools")
}

impl Server {
    fn start() -> Self {
        Self::start_in(None)
    }

    fn start_in(directory: Option<&std::path::Path>) -> Self {
        Self::start_configured(directory, None, None)
    }

    fn start_with_max_sessions(directory: &std::path::Path, max_sessions: usize) -> Self {
        Self::start_configured(Some(directory), Some(max_sessions), None)
    }

    fn start_with_max_file_size(directory: &std::path::Path, max_file_size_mib: u64) -> Self {
        Self::start_configured(Some(directory), None, Some(max_file_size_mib))
    }

    /// Starts a server in discovery mode (the meta-tools only).
    fn start_discovery(directory: &std::path::Path) -> Self {
        let mut command = Command::new(bin_path());
        command
            .args(["--transport", "stdio", "--log-level", "error"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .current_dir(directory);
        let mut child = command.spawn().expect("spawn server");
        let stdin = child.stdin.take().expect("stdin");
        let stdout = BufReader::new(child.stdout.take().expect("stdout"));
        let mut s = Self {
            child,
            stdin,
            stdout,
            next_id: 1,
        };
        s.initialize();
        s
    }

    /// Starts a server in `directory` with extra environment variables set.
    fn start_with_env(directory: &std::path::Path, env: &[(&str, &str)]) -> Self {
        let mut command = Command::new(bin_path());
        command
            .args([
                "--transport",
                "stdio",
                "--tool-mode",
                "full",
                "--log-level",
                "error",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .current_dir(directory);
        for (name, value) in env {
            command.env(name, value);
        }
        let mut child = command.spawn().expect("spawn server");
        let stdin = child.stdin.take().expect("stdin");
        let stdout = BufReader::new(child.stdout.take().expect("stdout"));
        let mut s = Self {
            child,
            stdin,
            stdout,
            next_id: 1,
        };
        s.initialize();
        s
    }

    fn start_configured(
        directory: Option<&std::path::Path>,
        max_sessions: Option<usize>,
        max_file_size_mib: Option<u64>,
    ) -> Self {
        let mut command = Command::new(bin_path());
        command
            .args([
                "--transport",
                "stdio",
                "--tool-mode",
                "full",
                "--log-level",
                "error",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .current_dir(directory.unwrap_or_else(|| std::path::Path::new(".")));
        if let Some(max_sessions) = max_sessions {
            command.env("CSV_MAX_SESSIONS", max_sessions.to_string());
        }
        if let Some(max_file_size_mib) = max_file_size_mib {
            command.env("CSV_MAX_FILE_SIZE", max_file_size_mib.to_string());
        }
        let mut child = command.spawn().expect("spawn server");
        let stdin = child.stdin.take().expect("stdin");
        let stdout = BufReader::new(child.stdout.take().expect("stdout"));
        let mut s = Self {
            child,
            stdin,
            stdout,
            next_id: 1,
        };
        s.initialize();
        s
    }

    fn send(&mut self, msg: Value) {
        writeln!(self.stdin, "{msg}").expect("write");
        self.stdin.flush().expect("flush");
    }

    fn recv(&mut self) -> Value {
        let mut line = String::new();
        self.stdout.read_line(&mut line).expect("read");
        serde_json::from_str(&line).unwrap_or_else(|e| panic!("JSON lỗi: {e}\n{line}"))
    }

    /// Read messages until the response for `id` arrives, skipping notifications
    /// and responses to other requests (for example a cancelled one).
    fn recv_response(&mut self, id: u64) -> Value {
        loop {
            let msg = self.recv();
            if msg.get("id").and_then(Value::as_u64) == Some(id) {
                return msg;
            }
        }
    }

    fn initialize(&mut self) {
        self.send(json!({
            "jsonrpc": "2.0", "id": 0, "method": "initialize",
            "params": {"protocolVersion": "2026-07-28", "capabilities": {},
                       "clientInfo": {"name": "test", "version": "1.0"}}
        }));
        self.recv();
        self.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized", "params": {}}));
    }

    /// Call a tool, returning `structuredContent`.
    fn call(&mut self, name: &str, args: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(json!({
            "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": name, "arguments": args}
        }));
        let res = self.recv();
        res["result"]["structuredContent"].clone()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn write_csv(dir: &std::path::Path, name: &str, content: &str) -> std::path::PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, content).expect("write csv");
    p
}

const SAMPLE: &str = "name,dept,salary\nAn,Eng,100\nBinh,Eng,200\nChi,Sales,150\nDung,Sales,300\n";

#[test]
fn load_filter_undo_redo_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let csv = write_csv(dir.path(), "d.csv", SAMPLE);
    let mut s = Server::start();

    let load = s.call("load_csv", json!({"file_path": csv.to_string_lossy()}));
    assert_eq!(load["success"], true, "load={load}");
    assert_eq!(load["rows"], 4);
    assert_eq!(load["columns"], 3);
    let sid = load["session_id"].as_str().unwrap().to_string();

    let f = s.call(
        "filter_rows",
        json!({"session_id": sid, "conditions": [{"column": "salary", "operator": ">", "value": 150}]}),
    );
    assert_eq!(f["rows_after"], 2, "filter={f}");

    let u = s.call("undo", json!({"session_id": sid}));
    assert_eq!(u["rows"], 4, "undo phải về 4 dòng: {u}");

    let r = s.call("redo", json!({"session_id": sid}));
    assert_eq!(r["rows"], 2, "redo phải về 2 dòng: {r}");
}

#[test]
fn restart_recovery_edit_undo_redo() {
    let dir = tempfile::tempdir().unwrap();
    let csv = write_csv(dir.path(), "recovery.csv", SAMPLE);
    let mut server = Server::start_in(Some(dir.path()));

    let load = server.call("load_csv", json!({"file_path": csv.to_string_lossy()}));
    assert_eq!(load["success"], true, "load={load}");
    let session_id = load["session_id"].as_str().unwrap().to_string();

    let edit = server.call(
        "filter_rows",
        json!({
            "session_id": session_id,
            "conditions": [{"column": "salary", "operator": ">", "value": 100}]
        }),
    );
    assert_eq!(edit["success"], true, "edit={edit}");
    assert_eq!(edit["rows_after"], 3);

    let undo = server.call("undo", json!({"session_id": session_id}));
    assert_eq!(undo["success"], true, "undo={undo}");
    assert_eq!(undo["rows"], 4);
    drop(server);

    let mut recovered = Server::start_in(Some(dir.path()));
    let info = recovered.call("get_session_info", json!({"session_id": session_id}));
    assert_eq!(info["success"], true, "recovered session missing: {info}");
    assert_eq!(
        info["rows"], 4,
        "restart must preserve the undo cursor: {info}"
    );

    let redo = recovered.call("redo", json!({"session_id": session_id}));
    assert_eq!(
        redo["success"], true,
        "redo branch was not recovered: {redo}"
    );
    assert_eq!(
        redo["rows"], 3,
        "redo must restore the edited revision: {redo}"
    );
}

#[test]
fn checkpoint_cycle_replays_operation_logs_and_retains_history_past_100_revisions() {
    const MAX_HISTORY: usize = 100;
    const MUTATIONS: usize = 104;

    let dir = tempfile::tempdir().unwrap();
    let csv = write_csv(dir.path(), "checkpoint-cycle.csv", SAMPLE);
    let mut server = Server::start_in(Some(dir.path()));
    let load = server.call("load_csv", json!({"file_path": csv.to_string_lossy()}));
    assert_eq!(load["success"], true, "load={load}");
    let session_id = load["session_id"].as_str().unwrap().to_string();

    for index in 0..MUTATIONS {
        let result = server.call(
            "update_column",
            json!({"session_id": session_id, "column": "name", "operation": "upper"}),
        );
        assert_eq!(result["success"], true, "mutation {index} failed: {result}");
    }

    let checkpoint_dir = dir.path().join(".csv_checkpoints");
    let manifest_path = checkpoint_dir.join(format!("{session_id}.manifest.json"));
    let manifest: Value = serde_json::from_slice(&std::fs::read(&manifest_path).unwrap()).unwrap();
    let checkpoints = manifest["checkpoints"].as_object().unwrap();
    let operation_logs = manifest["operation_logs"].as_object().unwrap();
    assert_eq!(
        manifest["retained_revision_ids"].as_array().unwrap().len(),
        MAX_HISTORY
    );
    assert_eq!(checkpoints.len(), 20, "checkpoint every fifth revision");
    assert_eq!(
        operation_logs.len(),
        80,
        "retain all logs from anchor through current"
    );
    assert!(checkpoints.contains_key("5"), "seq 5 is the replay anchor");
    assert!(checkpoints.contains_key("10"));
    assert!(checkpoints.contains_key("100"));
    assert!(
        !checkpoints.contains_key("104"),
        "current revision uses its operation log"
    );
    assert!(
        !checkpoints.contains_key("0"),
        "expired root checkpoint is pruned"
    );

    drop(server);
    let mut recovered = Server::start_in(Some(dir.path()));
    let info = recovered.call("get_session_info", json!({"session_id": session_id}));
    assert_eq!(info["success"], true, "session failed to replay: {info}");
    assert_eq!(info["rows"], 4);
    let history = recovered.call("get_history", json!({"session_id": session_id}));
    assert_eq!(history["revisions"].as_array().unwrap().len(), MAX_HISTORY);

    let undo = recovered.call("undo", json!({"session_id": session_id}));
    assert_eq!(undo["success"], true, "undo current logged revision={undo}");
    drop(recovered);
    let mut recovered = Server::start_in(Some(dir.path()));
    let redo = recovered.call("redo", json!({"session_id": session_id}));
    assert_eq!(redo["success"], true, "redo branch after restart={redo}");

    let exported = dir.path().join("recovered.csv");
    let result = recovered.call(
        "export_csv",
        json!({"session_id": session_id, "file_path": exported.to_string_lossy(), "format": "csv"}),
    );
    assert_eq!(result["success"], true, "export recovered state={result}");
    let output = std::fs::read_to_string(exported).unwrap();
    assert!(
        output.contains("AN,Eng,100"),
        "replayed edits should be visible: {output}"
    );
}

#[test]
fn restart_recovery_after_clear_history() {
    let dir = tempfile::tempdir().unwrap();
    let csv = write_csv(dir.path(), "clear-recovery.csv", SAMPLE);
    let mut server = Server::start_in(Some(dir.path()));

    let load = server.call("load_csv", json!({"file_path": csv.to_string_lossy()}));
    assert_eq!(load["success"], true, "load={load}");
    let session_id = load["session_id"].as_str().unwrap().to_string();
    let first_edit = server.call(
        "filter_rows",
        json!({
            "session_id": session_id,
            "conditions": [{"column": "salary", "operator": ">", "value": 100}]
        }),
    );
    assert_eq!(first_edit["rows_after"], 3);

    let clear = server.call("clear_history", json!({"session_id": session_id}));
    assert_eq!(clear["success"], true, "clear={clear}");
    assert_eq!(clear["rows"], 3);
    drop(server);

    let mut recovered = Server::start_in(Some(dir.path()));
    let info = recovered.call("get_session_info", json!({"session_id": session_id}));
    assert_eq!(info["success"], true, "recovered session missing: {info}");
    assert_eq!(
        info["rows"], 3,
        "restart must keep the cleared frame: {info}"
    );
    assert_eq!(
        info["can_undo"], false,
        "clear anchor is not undoable itself"
    );

    let second_edit = recovered.call(
        "filter_rows",
        json!({
            "session_id": session_id,
            "conditions": [{"column": "salary", "operator": ">", "value": 200}]
        }),
    );
    assert_eq!(second_edit["rows_after"], 1);
    let undo = recovered.call("undo", json!({"session_id": session_id}));
    assert_eq!(undo["success"], true, "undo after clear={undo}");
    assert_eq!(
        undo["rows"], 3,
        "undo must return to the clear anchor: {undo}"
    );
}

#[test]
fn restart_recovery_skips_session_with_missing_checkpoint() {
    let dir = tempfile::tempdir().unwrap();
    let csv = write_csv(dir.path(), "missing-checkpoint.csv", SAMPLE);
    let mut server = Server::start_in(Some(dir.path()));

    let load = server.call("load_csv", json!({"file_path": csv.to_string_lossy()}));
    assert_eq!(load["success"], true, "load={load}");
    let session_id = load["session_id"].as_str().unwrap().to_string();
    drop(server);

    let manifest_path = dir
        .path()
        .join(".csv_checkpoints")
        .join(format!("{session_id}.manifest.json"));
    let manifest: Value = serde_json::from_slice(&std::fs::read(&manifest_path).unwrap()).unwrap();
    let checkpoint_file = manifest["checkpoints"]
        .as_object()
        .unwrap()
        .values()
        .next()
        .unwrap()["file"]
        .as_str()
        .unwrap();
    std::fs::remove_file(dir.path().join(".csv_checkpoints").join(checkpoint_file)).unwrap();

    let mut restarted = Server::start_in(Some(dir.path()));
    let info = restarted.call("get_session_info", json!({"session_id": session_id}));
    assert_eq!(
        info["success"], false,
        "incomplete recovery should be skipped: {info}"
    );
    assert_eq!(
        info["code"], "invalid_session",
        "unexpected recovery result: {info}"
    );
}

#[test]
fn restart_recovery_skips_session_with_corrupt_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let csv = write_csv(dir.path(), "corrupt-manifest.csv", SAMPLE);
    let mut server = Server::start_in(Some(dir.path()));

    let load = server.call("load_csv", json!({"file_path": csv.to_string_lossy()}));
    assert_eq!(load["success"], true, "load={load}");
    let session_id = load["session_id"].as_str().unwrap().to_string();
    drop(server);

    let manifest_path = dir
        .path()
        .join(".csv_checkpoints")
        .join(format!("{session_id}.manifest.json"));
    let manifest: Value = serde_json::from_slice(&std::fs::read(&manifest_path).unwrap()).unwrap();
    let checkpoint_file = manifest["checkpoints"]
        .as_object()
        .unwrap()
        .values()
        .next()
        .unwrap()["file"]
        .as_str()
        .unwrap();
    let checkpoint_path = dir.path().join(".csv_checkpoints").join(checkpoint_file);
    std::fs::write(&manifest_path, b"{corrupt json").unwrap();

    let mut restarted = Server::start_in(Some(dir.path()));
    let info = restarted.call("get_session_info", json!({"session_id": session_id}));
    assert_eq!(
        info["success"], false,
        "corrupt manifest session should be skipped: {info}"
    );
    assert_eq!(
        info["code"], "invalid_session",
        "unexpected recovery result: {info}"
    );
    assert!(
        checkpoint_path.is_file(),
        "artifacts for a corrupt manifest must be preserved"
    );

    let another_load = restarted.call("load_csv", json!({"file_path": csv.to_string_lossy()}));
    assert_eq!(
        another_load["success"], true,
        "server should remain usable after skipping corrupt manifest: {another_load}"
    );
}

#[test]
fn restart_recovery_cleans_only_valid_session_orphan_checkpoints() {
    let dir = tempfile::tempdir().unwrap();
    let csv = write_csv(dir.path(), "orphan-cleanup.csv", SAMPLE);
    let mut server = Server::start_in(Some(dir.path()));

    let load = server.call("load_csv", json!({"file_path": csv.to_string_lossy()}));
    assert_eq!(load["success"], true, "load={load}");
    let session_id = load["session_id"].as_str().unwrap().to_string();
    drop(server);

    let checkpoint_dir = dir.path().join(".csv_checkpoints");
    let manifest_path = checkpoint_dir.join(format!("{session_id}.manifest.json"));
    let manifest: Value = serde_json::from_slice(&std::fs::read(&manifest_path).unwrap()).unwrap();
    let checkpoint_file = manifest["checkpoints"]
        .as_object()
        .unwrap()
        .values()
        .next()
        .unwrap()["file"]
        .as_str()
        .unwrap();
    let referenced = checkpoint_dir.join(checkpoint_file);
    let orphan = checkpoint_dir.join(format!("checkpoint_{session_id}_999_deadbeef.ipc"));
    let invalid_name = checkpoint_dir.join(format!("checkpoint_{session_id}_bad.ipc"));
    let unrelated = checkpoint_dir.join("operator-notes.txt");
    std::fs::copy(&referenced, &orphan).unwrap();
    std::fs::write(&invalid_name, b"not a managed checkpoint").unwrap();
    std::fs::write(&unrelated, b"keep this file").unwrap();

    let mut restarted = Server::start_in(Some(dir.path()));
    let info = restarted.call("get_session_info", json!({"session_id": session_id}));
    assert_eq!(info["success"], true, "session should recover: {info}");
    assert!(referenced.is_file(), "manifest-referenced checkpoint stays");
    assert!(!orphan.exists(), "valid unreferenced checkpoint is removed");
    assert!(invalid_name.is_file(), "unrecognized checkpoint name stays");
    assert!(unrelated.is_file(), "unrelated file stays");
}

#[test]
fn preview_is_limited_to_five_rows() {
    let dir = tempfile::tempdir().unwrap();
    let mut content = String::from("a,b\n");
    for i in 0..100 {
        content.push_str(&format!("{i},{}\n", i * 2));
    }
    let csv = write_csv(dir.path(), "big.csv", &content);
    let mut s = Server::start();

    let load = s.call("load_csv", json!({"file_path": csv.to_string_lossy()}));
    assert_eq!(load["rows"], 100);
    assert_eq!(
        load["preview"].as_array().unwrap().len(),
        5,
        "preview phải tối đa 5 dòng"
    );
}

#[test]
fn filter_or_returns_subset_not_everything() {
    let dir = tempfile::tempdir().unwrap();
    let csv = write_csv(dir.path(), "d.csv", SAMPLE);
    let mut s = Server::start();
    let sid = s.call("load_csv", json!({"file_path": csv.to_string_lossy()}))["session_id"]
        .as_str()
        .unwrap()
        .to_string();

    let f = s.call(
        "filter_rows",
        json!({"session_id": sid, "mode": "or", "conditions": [
            {"column": "salary", "operator": "==", "value": 100},
            {"column": "salary", "operator": "==", "value": 200}
        ]}),
    );
    assert_eq!(f["rows_after"], 2, "or phải trả đúng tập con: {f}");
}

#[test]
fn sort_and_group_work() {
    let dir = tempfile::tempdir().unwrap();
    let csv = write_csv(dir.path(), "d.csv", SAMPLE);
    let mut s = Server::start();
    let sid = s.call("load_csv", json!({"file_path": csv.to_string_lossy()}))["session_id"]
        .as_str()
        .unwrap()
        .to_string();

    let sorted = s.call(
        "sort_data",
        json!({"session_id": sid, "columns": [{"column": "salary", "ascending": false}]}),
    );
    assert_eq!(sorted["success"], true, "sort={sorted}");

    let g = s.call(
        "group_by_aggregate",
        json!({"session_id": sid, "group_by": ["dept"], "aggregations": {"salary": "sum"}}),
    );
    assert_eq!(g["success"], true, "group={g}");
    assert_eq!(g["rows"], 2, "hai nhóm dept");
    let cols: Vec<String> = g["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert!(cols.contains(&"salary_sum".to_string()), "cols={cols:?}");
}

#[test]
fn save_writes_file() {
    let dir = tempfile::tempdir().unwrap();
    let csv = write_csv(dir.path(), "d.csv", SAMPLE);
    let mut s = Server::start();
    let sid = s.call("load_csv", json!({"file_path": csv.to_string_lossy()}))["session_id"]
        .as_str()
        .unwrap()
        .to_string();

    let out = dir.path().join("out.csv");
    let r = s.call(
        "save_csv",
        json!({"session_id": sid, "file_path": out.to_string_lossy()}),
    );
    assert_eq!(r["success"], true, "save={r}");
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(text.contains("name"), "phải có header: {text}");
    assert!(text.contains("Dung"), "phải có dữ liệu: {text}");
}

#[test]
fn errors_have_stable_codes() {
    let dir = tempfile::tempdir().unwrap();
    let csv = write_csv(dir.path(), "d.csv", SAMPLE);
    let mut s = Server::start();

    // Session does not exist.
    let e = s.call(
        "load_csv",
        json!({"file_path": csv.to_string_lossy(), "session_id": "khong-ton-tai"}),
    );
    assert_eq!(e["code"], "invalid_session", "e={e}");

    // File does not exist.
    let e = s.call("load_csv", json!({"file_path": "/nope/x.csv"}));
    assert_eq!(e["success"], false, "e={e}");

    let sid = s.call("load_csv", json!({"file_path": csv.to_string_lossy()}))["session_id"]
        .as_str()
        .unwrap()
        .to_string();

    // Column does not exist.
    let e = s.call(
        "filter_rows",
        json!({"session_id": sid, "conditions": [{"column": "zzz", "operator": ">", "value": 1}]}),
    );
    assert_eq!(e["code"], "column_not_found", "e={e}");

    // Invalid mode.
    let e = s.call(
        "filter_rows",
        json!({"session_id": sid, "mode": "xor",
               "conditions": [{"column": "salary", "operator": ">", "value": 1}]}),
    );
    assert_eq!(e["success"], false, "e={e}");

    // Rename creates a duplicate name.
    let e = s.call(
        "rename_columns",
        json!({"session_id": sid, "mapping": {"name": "dept"}}),
    );
    assert_eq!(e["code"], "duplicate_column_names", "e={e}");

    let e = s.call(
        "select_columns",
        json!({"session_id": sid, "columns": ["name", "name"]}),
    );
    assert_eq!(e["code"], "duplicate_column_names", "duplicate select={e}");

    // Undo when nothing is left.
    let e = s.call("undo", json!({"session_id": sid}));
    assert_eq!(e["code"], "no_operations_to_undo", "e={e}");
}

#[test]
fn close_session_removes_it() {
    let dir = tempfile::tempdir().unwrap();
    let csv = write_csv(dir.path(), "d.csv", SAMPLE);
    let mut s = Server::start();
    let sid = s.call("load_csv", json!({"file_path": csv.to_string_lossy()}))["session_id"]
        .as_str()
        .unwrap()
        .to_string();

    let c = s.call("close_session", json!({"session_id": sid}));
    assert_eq!(c["success"], true, "close={c}");

    let e = s.call("get_session_info", json!({"session_id": sid}));
    assert_eq!(e["code"], "invalid_session", "sau close: {e}");
}

#[test]
fn load_from_content_works() {
    let mut s = Server::start();
    let r = s.call(
        "load_csv_from_content",
        json!({"content": "a,b\n1,2\n3,4\n"}),
    );
    assert_eq!(r["success"], true, "load content={r}");
    assert_eq!(r["rows"], 2);
    assert_eq!(r["columns"], 2);
}

#[test]
fn content_and_url_load_clear_previous_source_overwrite_target() {
    use std::io::{Read, Write};

    let dir = tempfile::tempdir().unwrap();
    let csv = write_csv(dir.path(), "source.csv", SAMPLE);
    let source_bytes = std::fs::read(&csv).unwrap();
    let mut server = Server::start_in(Some(dir.path()));
    let loaded = server.call("load_csv", json!({"file_path": csv.to_string_lossy()}));
    let session_id = loaded["session_id"].as_str().unwrap().to_string();
    assert_eq!(loaded["success"], true, "local load={loaded}");

    let content = server.call(
        "load_csv_from_content",
        json!({"session_id": session_id, "content": "name,value\ncontent,7\n"}),
    );
    assert_eq!(content["success"], true, "content load={content}");
    assert!(
        server.call("get_session_info", json!({"session_id": session_id}))["file_path"].is_null()
    );
    assert_eq!(std::fs::read(&csv).unwrap(), source_bytes);

    // The URL half needs a loopback listener; skip it where binding is blocked.
    let Some(listener) = bind_loopback() else {
        return;
    };
    let address = listener.local_addr().unwrap();
    let body = "name,value\nurl,9\n".to_string();
    let url_server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0u8; 1024];
        let _ = stream.read(&mut request);
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/csv\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        stream.write_all(response.as_bytes()).unwrap();
    });
    let url = format!("http://{address}/replacement.csv");
    let from_url = server.call(
        "load_csv_from_url",
        json!({"session_id": session_id, "url": url}),
    );
    url_server.join().unwrap();
    assert_eq!(from_url["success"], true, "URL load={from_url}");
    assert!(
        server.call("get_session_info", json!({"session_id": session_id}))["file_path"].is_null()
    );
    assert_eq!(std::fs::read(&csv).unwrap(), source_bytes);
}

#[test]
fn failed_load_inputs_do_not_consume_session_quota() {
    let dir = tempfile::tempdir().unwrap();
    let empty = dir.path().join("empty.csv");
    std::fs::write(&empty, b"").unwrap();

    // Each failed new-session load must leave the sole quota slot available.
    for (tool, args) in [
        ("load_csv", json!({"file_path": empty.to_string_lossy()})),
        ("load_csv_from_content", json!({"content": ""})),
        ("load_csv_from_url", json!({"url": "not a valid URL"})),
    ] {
        let mut server = Server::start_with_max_sessions(dir.path(), 1);
        let failed = server.call(tool, args);
        assert_eq!(failed["success"], false, "{tool} should fail: {failed}");

        let valid = server.call(
            "load_csv_from_content",
            json!({"content": "name,value\nAn,1\n"}),
        );
        assert_eq!(valid["success"], true, "quota leaked after {tool}: {valid}");
        let health = server.call("health_check", json!({}));
        assert_eq!(health["active_sessions"], 1, "health={health}");
    }
}

#[test]
fn remaining_transformations_over_mcp() {
    let dir = tempfile::tempdir().unwrap();
    // Duplicate rows, a null-ish empty cell, and mixed-case strings.
    let content = "name,dept,salary\nAn,Eng,100\nAn,Eng,100\nBinh,Eng,200\nChi,Sales,150\n";
    let csv = write_csv(dir.path(), "d.csv", content);
    let mut s = Server::start();
    let sid = s.call("load_csv", json!({"file_path": csv.to_string_lossy()}))["session_id"]
        .as_str()
        .unwrap()
        .to_string();

    // remove_duplicates: 4 rows -> 3.
    let d = s.call("remove_duplicates", json!({"session_id": sid}));
    assert_eq!(d["success"], true, "dedup={d}");
    assert_eq!(d["rows_before"], 4);
    assert_eq!(d["rows_after"], 3);
    assert_eq!(d["duplicates_removed"], 1);

    // change_column_type: salary int -> float.
    let c = s.call(
        "change_column_type",
        json!({"session_id": sid, "column": "salary", "dtype": "float"}),
    );
    assert_eq!(c["success"], true, "cast={c}");
    assert_eq!(c["new_type"], "Float64");

    // update_column: upper-case the name column.
    let u = s.call(
        "update_column",
        json!({"session_id": sid, "column": "name", "operation": "upper"}),
    );
    assert_eq!(u["success"], true, "update={u}");
    assert_eq!(u["updated_sample"][0], "AN");

    // fill_missing_values: drop (no nulls here, so row count unchanged).
    let f = s.call(
        "fill_missing_values",
        json!({"session_id": sid, "strategy": "drop"}),
    );
    assert_eq!(f["success"], true, "fill={f}");
    assert_eq!(f["rows_after"], 3);

    // Undo the fill, then the update, then the cast, then the dedup -> back to 4 rows.
    for _ in 0..4 {
        s.call("undo", json!({"session_id": sid}));
    }
    let info = s.call("get_session_info", json!({"session_id": sid}));
    assert_eq!(info["rows"], 4, "undo hết phải về 4 dòng: {info}");
}

#[test]
fn change_column_type_coerce_reports_conversion_errors_over_mcp() {
    let mut s = Server::start();
    let loaded = s.call(
        "load_csv_from_content",
        json!({"content": "value\n12\nbad\n\n999999999999999999999999999\n"}),
    );
    assert_eq!(loaded["success"], true, "load={loaded}");
    let sid = loaded["session_id"].as_str().unwrap();

    let cast = s.call(
        "change_column_type",
        json!({"session_id": sid, "column": "value", "dtype": "int", "errors": "coerce"}),
    );
    assert_eq!(cast["success"], true, "cast={cast}");
    assert_eq!(cast["new_type"], "Int64");
    assert_eq!(cast["conversion_errors"], 2);
    assert_eq!(cast["null_count_before"], 1);
    assert_eq!(cast["null_count_after"], 3);
}

#[test]
fn failed_raise_cast_keeps_frame_dtype_and_revision_count() {
    let mut s = Server::start();
    let loaded = s.call(
        "load_csv_from_content",
        json!({"content": "value\n12\nbad\n"}),
    );
    let sid = loaded["session_id"].as_str().unwrap();
    let before = s.call("get_session_info", json!({"session_id": sid}));
    assert_eq!(before["revisions"], 1);

    let cast = s.call(
        "change_column_type",
        json!({"session_id": sid, "column": "value", "dtype": "int", "errors": "raise"}),
    );
    assert_eq!(cast["success"], false, "invalid cast should fail: {cast}");

    let after = s.call("get_session_info", json!({"session_id": sid}));
    assert_eq!(after["revisions"], before["revisions"]);
    assert_eq!(after["column_names"], before["column_names"]);
    assert_eq!(after["rows"], before["rows"]);
    let preview = s.call("preview_data", json!({"session_id": sid}));
    assert_eq!(preview["data"]["page"][1]["value"], "bad");
}

#[test]
fn add_formula_column_over_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let csv = write_csv(dir.path(), "d.csv", SAMPLE);
    let mut s = Server::start();
    let sid = s.call("load_csv", json!({"file_path": csv.to_string_lossy()}))["session_id"]
        .as_str()
        .unwrap()
        .to_string();

    // a + b style: salary * 2.
    let r = s.call(
        "add_column",
        json!({"session_id": sid, "name": "double", "formula": "salary * 2"}),
    );
    assert_eq!(r["success"], true, "formula={r}");
    assert_eq!(r["columns"], 4, "phải thêm 1 cột");

    // Conditional formula.
    let r2 = s.call(
        "add_column",
        json!({"session_id": sid, "name": "tier", "formula": "if(salary > 150, \"high\", \"low\")"}),
    );
    assert_eq!(r2["success"], true, "if-formula={r2}");
    assert_eq!(r2["columns"], 5);

    // Out-of-grammar formula is rejected with a stable code.
    let bad = s.call(
        "add_column",
        json!({"session_id": sid, "name": "x", "formula": "lambda row: 1"}),
    );
    assert_eq!(bad["success"], false, "lambda phải bị từ chối: {bad}");
    assert_eq!(bad["code"], "unsupported_expression");

    // Unknown column is rejected.
    let bad2 = s.call(
        "add_column",
        json!({"session_id": sid, "name": "y", "formula": "nosuchcol + 1"}),
    );
    assert_eq!(bad2["success"], false, "unknown column: {bad2}");
}

#[test]
fn history_restore_clear_export_over_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let csv = write_csv(dir.path(), "d.csv", SAMPLE);
    let mut s = Server::start();
    let sid = s.call("load_csv", json!({"file_path": csv.to_string_lossy()}))["session_id"]
        .as_str()
        .unwrap()
        .to_string();

    // Two mutations: filter then sort.
    s.call(
        "filter_rows",
        json!({"session_id": sid, "conditions": [{"column": "salary", "operator": ">", "value": 150}]}),
    );
    s.call(
        "sort_data",
        json!({"session_id": sid, "columns": [{"column": "salary", "ascending": false}]}),
    );

    // get_history lists revisions; grab the filter revision id.
    let hist = s.call("get_history", json!({"session_id": sid}));
    let revs = hist["revisions"].as_array().unwrap();
    let filter_rev = revs
        .iter()
        .find(|r| r["operation"] == "filter")
        .expect("filter revision")["id"]
        .as_str()
        .unwrap()
        .to_string();

    // restore_to_operation to the filter revision -> 2 rows.
    let r = s.call(
        "restore_to_operation",
        json!({"session_id": sid, "operation_id": filter_rev}),
    );
    assert_eq!(r["success"], true, "restore={r}");
    assert_eq!(r["rows"], 2);

    // export_history to JSON.
    let out = dir.path().join("hist.json");
    let e = s.call(
        "export_history",
        json!({"session_id": sid, "file_path": out.to_string_lossy(), "format": "json"}),
    );
    assert_eq!(e["success"], true, "export={e}");
    assert!(out.exists(), "file history phải được ghi");
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(
        text.contains("filter"),
        "JSON history phải có operation: {text}"
    );

    // export_history with a bad format is rejected.
    let bad_target = dir.path().join("h.xml");
    std::fs::write(&bad_target, b"keep-existing-bytes").unwrap();
    let bad = s.call(
        "export_history",
        json!({"session_id": sid, "file_path": bad_target.to_string_lossy(), "format": "xml"}),
    );
    assert_eq!(bad["success"], false, "format lạ phải bị từ chối: {bad}");
    assert_eq!(std::fs::read(&bad_target).unwrap(), b"keep-existing-bytes");

    // clear_history keeps the frame; undo after clear returns to the anchor.
    let c = s.call("clear_history", json!({"session_id": sid}));
    assert_eq!(c["success"], true, "clear={c}");
    assert_eq!(c["rows"], 2, "clear giữ bảng hiện tại");
    let info = s.call("get_session_info", json!({"session_id": sid}));
    assert_eq!(info["rows"], 2);
}

#[test]
fn export_csv_formats_over_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let csv = write_csv(dir.path(), "d.csv", SAMPLE);
    let mut s = Server::start();
    let sid = s.call("load_csv", json!({"file_path": csv.to_string_lossy()}))["session_id"]
        .as_str()
        .unwrap()
        .to_string();

    // CSV export.
    let out_csv = dir.path().join("out.csv");
    let r = s.call(
        "export_csv",
        json!({"session_id": sid, "file_path": out_csv.to_string_lossy(), "format": "csv"}),
    );
    assert_eq!(r["success"], true, "csv export={r}");
    assert!(out_csv.exists());

    let source_before_mismatch = std::fs::read(&csv).unwrap();
    let wrong_format = s.call(
        "export_csv",
        json!({"session_id": sid, "file_path": csv.to_string_lossy(), "format": "parquet"}),
    );
    assert_eq!(
        wrong_format["success"], false,
        "wrong source format={wrong_format}"
    );
    assert_eq!(wrong_format["code"], "format_mismatch");
    assert_eq!(
        std::fs::read(&csv).unwrap(),
        source_before_mismatch,
        "rejecting a format mismatch must preserve source bytes"
    );

    let out_utf16 = dir.path().join("out-utf16.csv");
    let r = s.call(
        "export_csv",
        json!({"session_id": sid, "file_path": out_utf16.to_string_lossy(), "format": "csv", "encoding": "utf-16-le"}),
    );
    assert_eq!(r["success"], true, "utf-16-le csv export={r}");
    let utf16_bytes = std::fs::read(&out_utf16).unwrap();
    assert!(!utf16_bytes.starts_with(&[0xff, 0xfe]));
    let units: Vec<u16> = utf16_bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
        .collect();
    assert!(String::from_utf16(&units).unwrap().contains("name"));

    let out_utf16_bom = dir.path().join("out-utf16-bom.csv");
    let r = s.call(
        "export_csv",
        json!({"session_id": sid, "file_path": out_utf16_bom.to_string_lossy(), "format": "csv", "encoding": "utf-16"}),
    );
    assert_eq!(r["success"], true, "utf-16 csv export={r}");
    let utf16_bom_bytes = std::fs::read(&out_utf16_bom).unwrap();
    let payload = if cfg!(target_endian = "little") {
        assert!(utf16_bom_bytes.starts_with(&[0xff, 0xfe]));
        &utf16_bom_bytes[2..]
    } else {
        assert!(utf16_bom_bytes.starts_with(&[0xfe, 0xff]));
        &utf16_bom_bytes[2..]
    };
    let units: Vec<u16> = payload
        .as_chunks::<2>()
        .0
        .iter()
        .map(|chunk| {
            if cfg!(target_endian = "little") {
                u16::from_le_bytes([chunk[0], chunk[1]])
            } else {
                u16::from_be_bytes([chunk[0], chunk[1]])
            }
        })
        .collect();
    assert!(String::from_utf16(&units).unwrap().contains("name"));

    let out_utf16_tsv = dir.path().join("out-utf16.tsv");
    let r = s.call(
        "export_csv",
        json!({"session_id": sid, "file_path": out_utf16_tsv.to_string_lossy(), "format": "tsv", "encoding": "utf-16-be"}),
    );
    assert_eq!(r["success"], true, "utf-16-be tsv export={r}");
    let utf16_tsv_bytes = std::fs::read(&out_utf16_tsv).unwrap();
    assert!(!utf16_tsv_bytes.starts_with(&[0xfe, 0xff]));
    let units: Vec<u16> = utf16_tsv_bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|chunk| u16::from_be_bytes([chunk[0], chunk[1]]))
        .collect();
    assert!(String::from_utf16(&units).unwrap().contains('\t'));

    // JSON export: valid JSON array of row objects.
    let out_json = dir.path().join("out.json");
    let r = s.call(
        "export_csv",
        json!({"session_id": sid, "file_path": out_json.to_string_lossy(), "format": "json"}),
    );
    assert_eq!(r["success"], true, "json export={r}");
    let text = std::fs::read_to_string(&out_json).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&text).expect("JSON hợp lệ");
    assert!(parsed.is_array(), "JSON export phải là mảng: {text}");
    assert_eq!(parsed.as_array().unwrap().len(), 4, "4 dòng");

    // JSON stays UTF-8 and round-trips non-ASCII text without a BOM.
    let unicode = s.call(
        "load_csv_from_content",
        json!({"content": "name,note\nAn,Tiếng Việt 🐈\n"}),
    );
    assert_eq!(unicode["success"], true, "unicode load={unicode}");
    let unicode_sid = unicode["session_id"].as_str().unwrap();
    let unicode_json = dir.path().join("unicode.json");
    let exported = s.call(
        "export_csv",
        json!({"session_id": unicode_sid, "file_path": unicode_json.to_string_lossy(), "format": "json"}),
    );
    assert_eq!(exported["success"], true, "unicode export={exported}");
    let unicode_bytes = std::fs::read(&unicode_json).unwrap();
    assert!(
        !unicode_bytes.starts_with(&[0xef, 0xbb, 0xbf]),
        "JSON export has no BOM"
    );
    let unicode_value: Value = serde_json::from_slice(&unicode_bytes).expect("strict UTF-8 JSON");
    assert_eq!(unicode_value[0]["note"], "Tiếng Việt 🐈");

    // TSV export.
    let out_tsv = dir.path().join("out.tsv");
    let r = s.call(
        "export_csv",
        json!({"session_id": sid, "file_path": out_tsv.to_string_lossy(), "format": "tsv"}),
    );
    assert_eq!(r["success"], true, "tsv export={r}");
    let tsv = std::fs::read_to_string(&out_tsv).unwrap();
    assert!(tsv.contains('\t'), "TSV phải dùng tab: {tsv}");

    // Excel export is a zipped XLSX workbook written through the MCP tool.
    let out_excel = dir.path().join("out.xlsx");
    let r = s.call(
        "export_csv",
        json!({"session_id": sid, "file_path": out_excel.to_string_lossy(), "format": "excel"}),
    );
    assert_eq!(r["success"], true, "Excel export={r}");
    let excel_bytes = std::fs::read(&out_excel).unwrap();
    assert!(excel_bytes.starts_with(b"PK\x03\x04"));
    assert!(
        excel_bytes.len() > 100,
        "XLSX payload should contain a workbook"
    );
    let mut workbook = zip::ZipArchive::new(std::fs::File::open(&out_excel).unwrap()).unwrap();
    let mut worksheet = String::new();
    workbook
        .by_name("xl/worksheets/sheet1.xml")
        .unwrap()
        .read_to_string(&mut worksheet)
        .unwrap();
    let mut strings = String::new();
    if let Ok(mut shared_strings) = workbook.by_name("xl/sharedStrings.xml") {
        shared_strings.read_to_string(&mut strings).unwrap();
    }
    let text_cells = format!("{worksheet}{strings}");
    assert!(text_cells.contains("name") && text_cells.contains("An"));
    assert!(
        worksheet.contains("<v>100</v>"),
        "numeric cells should remain numeric: {worksheet}"
    );
    let mut workbook: calamine::Xlsx<_> = calamine::open_workbook(&out_excel).unwrap();
    let sheet = calamine::Reader::worksheet_range(&mut workbook, "Sheet1").unwrap();
    assert_eq!(sheet.height(), 5, "header plus four data rows");
    assert_eq!(sheet.width(), 3);
    assert_eq!(
        sheet.get_value((0, 0)),
        Some(&calamine::Data::String("name".into()))
    );
    assert_eq!(
        sheet.get_value((1, 0)),
        Some(&calamine::Data::String("An".into()))
    );
    assert_eq!(sheet.get_value((1, 2)), Some(&calamine::Data::Float(100.0)));

    // UTF-16 is only valid for CSV/TSV and must not touch an Excel target.
    let invalid_excel = dir.path().join("invalid-encoding.xlsx");
    let r = s.call(
        "export_csv",
        json!({"session_id": sid, "file_path": invalid_excel.to_string_lossy(), "format": "excel", "encoding": "utf-16-le"}),
    );
    assert_eq!(r["success"], false, "Excel must reject UTF-16 encoding={r}");
    assert!(!invalid_excel.exists());

    // Unsupported format is rejected and writes nothing.
    let out_bad = dir.path().join("out.xml");
    let r = s.call(
        "export_csv",
        json!({"session_id": sid, "file_path": out_bad.to_string_lossy(), "format": "xml"}),
    );
    assert_eq!(r["success"], false, "format lạ phải bị từ chối: {r}");
    assert!(!out_bad.exists(), "không được ghi file khi format lạ");
}

#[test]
fn load_csv_from_url_over_mcp() {
    use std::io::{Read, Write};

    // Serve one CSV response from a local TCP listener.
    let Some(listener) = bind_loopback() else {
        return;
    };
    let addr = listener.local_addr().unwrap();
    let body = "name,dept,salary\nAn,Eng,100\nBinh,Eng,200\n";
    let server = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf);
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/csv\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });

    let url = format!("http://{addr}/data.csv");
    let mut s = Server::start();
    let r = s.call("load_csv_from_url", json!({"url": url}));
    server.join().ok();

    assert_eq!(r["success"], true, "load url={r}");
    assert_eq!(r["rows"], 2);
    assert_eq!(r["columns"], 3);
    assert_eq!(r["source_url"], url);
    assert_eq!(r["preview"].as_array().unwrap().len(), 2);
}

#[test]
fn load_csv_from_chunked_url_enforces_actual_byte_limit_without_content_length() {
    use std::io::{Read, Write};

    let dir = tempfile::tempdir().unwrap();
    let Some(listener) = bind_loopback() else {
        return;
    };
    let addr = listener.local_addr().unwrap();
    let body = format!("value\n{}\n", "x".repeat(1024 * 1024));
    let server = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request);
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
                )
                .unwrap();
            for chunk in body.as_bytes().chunks(64 * 1024) {
                write!(stream, "{:X}\r\n", chunk.len()).unwrap();
                stream.write_all(chunk).unwrap();
                stream.write_all(b"\r\n").unwrap();
            }
            stream.write_all(b"0\r\n\r\n").unwrap();
        }
    });

    let mut s = Server::start_with_max_file_size(dir.path(), 1);
    let url = format!("http://{addr}/chunked.csv");
    let result = s.call("load_csv_from_url", json!({"url": url}));
    server.join().unwrap();
    assert_eq!(
        result["success"], false,
        "oversize body should fail: {result}"
    );
    assert_eq!(result["code"], "file_too_large", "result={result}");
    let health = s.call("health_check", json!({}));
    assert_eq!(
        health["active_sessions"], 0,
        "failed URL load leaked a session"
    );
}

#[test]
fn disable_and_manual_save_over_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let csv = write_csv(dir.path(), "d.csv", SAMPLE);
    let mut s = Server::start();
    let sid = s.call("load_csv", json!({"file_path": csv.to_string_lossy()}))["session_id"]
        .as_str()
        .unwrap()
        .to_string();

    // Configure auto-save with a custom target, then trigger a manual save.
    let target = dir.path().join("manual.csv");
    let c = s.call(
        "configure_auto_save",
        json!({"session_id": sid, "enabled": true, "mode": "after_operation",
               "strategy": "custom", "custom_path": target.to_string_lossy()}),
    );
    assert_eq!(c["success"], true, "configure={c}");

    let m = s.call("trigger_manual_save", json!({"session_id": sid}));
    assert_eq!(m["success"], true, "manual save={m}");
    assert!(target.exists(), "manual save phải ghi file đích");

    // Disable auto-save: enabled=false, mode=disabled.
    let d = s.call("disable_auto_save", json!({"session_id": sid}));
    assert_eq!(d["success"], true, "disable={d}");
    assert_eq!(d["enabled"], false);
    assert_eq!(d["mode"], "disabled");
}

#[test]
fn export_html_markdown_over_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let csv = write_csv(dir.path(), "d.csv", SAMPLE);
    let mut s = Server::start();
    let sid = s.call("load_csv", json!({"file_path": csv.to_string_lossy()}))["session_id"]
        .as_str()
        .unwrap()
        .to_string();

    let out_html = dir.path().join("out.html");
    let r = s.call(
        "export_csv",
        json!({"session_id": sid, "file_path": out_html.to_string_lossy(), "format": "html"}),
    );
    assert_eq!(r["success"], true, "html export={r}");
    let html = std::fs::read_to_string(&out_html).unwrap();
    assert!(
        html.contains("<table") && html.contains("<th>name</th>"),
        "html: {html}"
    );

    let out_md = dir.path().join("out.md");
    let r = s.call(
        "export_csv",
        json!({"session_id": sid, "file_path": out_md.to_string_lossy(), "format": "markdown"}),
    );
    assert_eq!(r["success"], true, "markdown export={r}");
    let md = std::fs::read_to_string(&out_md).unwrap();
    assert!(md.contains("| name |"), "markdown header: {md}");
}

#[test]
fn export_parquet_over_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let csv = write_csv(dir.path(), "d.csv", SAMPLE);
    let mut s = Server::start();
    let sid = s.call("load_csv", json!({"file_path": csv.to_string_lossy()}))["session_id"]
        .as_str()
        .unwrap()
        .to_string();

    let out_parquet = dir.path().join("out.parquet");
    let r = s.call(
        "export_csv",
        json!({"session_id": &sid, "file_path": out_parquet.to_string_lossy(), "format": "parquet"}),
    );
    assert_eq!(r["success"], true, "parquet export={r}");
    assert!(out_parquet.exists(), "parquet file must exist");
    let meta = std::fs::metadata(&out_parquet).unwrap();
    assert!(meta.len() > 0, "parquet file must not be empty");
    let round_trip = ParquetReader::new(std::fs::File::open(&out_parquet).unwrap())
        .finish()
        .expect("exported Parquet should be readable");
    assert_eq!(round_trip.shape(), (4, 3));
    assert_eq!(
        round_trip.column("name").unwrap().str().unwrap().get(0),
        Some("An")
    );
    assert_eq!(
        round_trip.column("salary").unwrap().i64().unwrap().get(3),
        Some(300)
    );
}

#[test]
fn workbook_sessions_work_over_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Server::start();

    let created = s.call("create_excel", json!({"sheet_names": ["Data", "Summary"]}));
    assert_eq!(created["success"], true, "create workbook={created}");
    let workbook_id = created["workbook"]["workbook_id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(created["workbook"]["sheet_count"], 2);

    let saved_path = dir.path().join("workbook.xlsx");
    let saved = s.call(
        "save_excel",
        json!({"workbook_id": workbook_id, "file_path": saved_path.to_string_lossy()}),
    );
    assert_eq!(saved["success"], true, "save workbook={saved}");
    assert!(saved_path.exists());

    let conflict = s.call(
        "load_excel",
        json!({"file_path": saved_path.to_string_lossy()}),
    );
    assert_eq!(
        conflict["success"], false,
        "second owner must conflict={conflict}"
    );
    let closed = s.call("close_excel", json!({"workbook_id": workbook_id}));
    assert_eq!(closed["closed"], true);

    let loaded = s.call(
        "load_excel",
        json!({"file_path": saved_path.to_string_lossy()}),
    );
    assert_eq!(loaded["success"], true, "load workbook={loaded}");
    let loaded_id = loaded["workbook"]["workbook_id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(loaded["workbook"]["sheets"][1]["name"], "Summary");

    let clone = s.call("clone_workbook", json!({"workbook_id": loaded_id}));
    assert_eq!(clone["success"], true, "clone workbook={clone}");
    let clone_id = clone["workbook"]["workbook_id"].as_str().unwrap();
    let compared = s.call(
        "compare_workbooks",
        json!({"left_workbook_id": loaded_id, "right_workbook_id": clone_id}),
    );
    assert_eq!(compared["success"], true, "compare workbook={compared}");
    assert_eq!(compared["comparison"]["changed_cells"], 0);

    let exported_path = dir.path().join("summary.xlsx");
    let exported = s.call(
        "export_excel",
        json!({"workbook_id": loaded_id, "file_path": exported_path.to_string_lossy(), "sheet_name": "Summary"}),
    );
    assert_eq!(exported["success"], true, "export sheet={exported}");
    let exported_book = s.call(
        "load_excel",
        json!({"file_path": exported_path.to_string_lossy()}),
    );
    assert_eq!(exported_book["workbook"]["sheet_count"], 1);

    for id in [
        loaded_id,
        clone_id.to_string(),
        exported_book["workbook"]["workbook_id"]
            .as_str()
            .unwrap()
            .to_string(),
    ] {
        let closed = s.call("close_excel", json!({"workbook_id": id}));
        assert_eq!(closed["closed"], true, "close workbook={closed}");
    }
}

#[test]
fn schema_quality_and_anomaly_validation_work_over_mcp() {
    let mut s = Server::start();
    let loaded = s.call(
        "load_csv_from_content",
        json!({"content": "number,label\n1,ok\n2,good\n3,ok\n100,very-long-value-that-is-not-like-the-other-labels\n"}),
    );
    let sid = loaded["session_id"].as_str().unwrap();

    let schema = s.call(
        "validate_schema",
        json!({"session_id": sid, "schema": {
            "number": {"type": "int", "min": 0},
            "label": {"pattern": "^[a-z]+$"},
            "absent": {"type": "string"}
        }}),
    );
    assert_eq!(schema["success"], true, "schema response={schema}");
    assert_eq!(schema["is_valid"], false);
    let schema_errors = schema["validation_errors"].as_array().unwrap();
    assert!(schema_errors
        .iter()
        .any(|e| e["column"] == "label" && e["rule"] == "pattern"));
    assert!(schema_errors
        .iter()
        .any(|e| e["column"] == "absent" && e["rule"] == "column"));

    let quality = s.call(
        "check_data_quality",
        json!({"session_id": sid, "rules": ["completeness"]}),
    );
    assert_eq!(quality["success"], true, "quality={quality}");
    assert_eq!(quality["quality_results"]["overall_score"], 100.0);
    let bad_rule = s.call(
        "check_data_quality",
        json!({"session_id": sid, "rules": ["typo"]}),
    );
    assert_eq!(bad_rule["success"], false);
    assert_eq!(bad_rule["code"], "unsupported_quality_rule");

    let invalid_sensitivity = s.call(
        "find_anomalies",
        json!({"session_id": sid, "sensitivity": 1.1}),
    );
    assert_eq!(invalid_sensitivity["success"], false);
    assert_eq!(invalid_sensitivity["code"], "invalid_sensitivity");
    let bad_method = s.call(
        "find_anomalies",
        json!({"session_id": sid, "methods": ["typo"]}),
    );
    assert_eq!(bad_method["success"], false);
    assert_eq!(bad_method["code"], "unsupported_anomaly_method");
    let anomalies = s.call(
        "find_anomalies",
        json!({"session_id": sid, "methods": ["statistical", "pattern"]}),
    );
    assert_eq!(anomalies["success"], true, "anomalies={anomalies}");
    assert_eq!(anomalies["sensitivity"], 0.95);
    assert!(anomalies["anomalies"]["summary"]["anomaly_score"]
        .as_f64()
        .unwrap()
        .is_finite());
}

#[test]
fn analytics_tools_work_over_mcp() {
    let mut s = Server::start();
    let loaded = s.call(
        "load_csv_from_content",
        json!({"content": "x,y,tag\n1,2,NaN\n2,4,x\n3,6,x\n4,8,\n100,200,y\n"}),
    );
    let sid = loaded["session_id"].as_str().unwrap();

    let stats = s.call("get_statistics", json!({"session_id": sid}));
    assert_eq!(stats["success"], true, "stats={stats}");
    assert_eq!(stats["statistics"]["x"]["count"], 5);
    assert_eq!(stats["statistics"]["x"]["percentiles"]["50"], 3.0);
    assert!(!stats["columns_analyzed"]
        .as_array()
        .unwrap()
        .contains(&json!("tag")));

    let column_stats = s.call(
        "get_column_statistics",
        json!({"session_id": sid, "column": "y"}),
    );
    assert_eq!(column_stats["success"], true, "column stats={column_stats}");
    assert_eq!(column_stats["statistics"]["mean"], 44.0);

    let correlation = s.call(
        "get_correlation_matrix",
        json!({"session_id": sid, "method": "spearman", "min_correlation": 0.9}),
    );
    assert_eq!(correlation["success"], true, "correlation={correlation}");
    assert_eq!(correlation["correlation_matrix"]["x"]["y"], 1.0);
    let invalid_method = s.call(
        "get_correlation_matrix",
        json!({"session_id": sid, "method": "kendall-tau"}),
    );
    assert_eq!(invalid_method["code"], "unsupported_correlation_method");

    let counts = s.call(
        "get_value_counts",
        json!({"session_id": sid, "column": "tag", "normalize": true}),
    );
    assert_eq!(counts["success"], true, "counts={counts}");
    assert_eq!(counts["null_count"], 1);
    assert!(counts["value_counts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|entry| entry["value"] == "NaN" && entry["is_null"] == false));
    assert!(counts["value_counts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|entry| entry["value"].is_null() && entry["is_null"] == true));

    let outliers = s.call(
        "detect_outliers",
        json!({"session_id": sid, "method": "iqr", "threshold": 1.5}),
    );
    assert_eq!(outliers["success"], true, "outliers={outliers}");
    assert!(outliers["total_outliers"].as_u64().unwrap() > 0);
    let invalid_threshold = s.call(
        "detect_outliers",
        json!({"session_id": sid, "threshold": 0}),
    );
    assert_eq!(invalid_threshold["code"], "invalid_threshold");
}

#[test]
fn profile_data_and_audit_over_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Server::start();
    let loaded = s.call(
        "load_csv_from_content",
        json!({"content": "x,y,tag\n1,2,a\n2,4,b\n3,6,a\n4,8,\n100,200,c\n"}),
    );
    let sid = loaded["session_id"].as_str().unwrap().to_string();

    // Default profile includes correlations, outliers and a quality score.
    let profile = s.call("profile_data", json!({"session_id": sid}));
    assert_eq!(profile["success"], true, "profile={profile}");
    let body = &profile["profile"];
    assert_eq!(body["overview"]["rows"], 5);
    assert_eq!(body["overview"]["columns"], 3);
    assert_eq!(body["columns"].as_array().unwrap().len(), 3);
    assert!(body["correlations"]["x"]["y"].is_number());
    assert!(body["outliers"]["total_outliers"].is_number());
    assert!(body["data_quality_score"].as_f64().unwrap().is_finite());

    // Disabling both optional sections drops their keys.
    let lean = s.call(
        "profile_data",
        json!({"session_id": sid, "include_correlations": false, "include_outliers": false}),
    );
    assert_eq!(lean["success"], true, "lean={lean}");
    assert!(lean["profile"].get("correlations").is_none());
    assert!(lean["profile"].get("outliers").is_none());
    assert!(lean["profile"]["data_quality_score"].is_number());

    // Each high-level call records exactly one audit entry and no revision.
    let stats = s.call("get_statistics", json!({"session_id": sid}));
    assert_eq!(stats["success"], true, "stats={stats}");
    let hist = s.call("get_history", json!({"session_id": sid}));
    let audit = hist["audit"].as_array().unwrap();
    assert_eq!(audit.len(), 3, "audit={audit:?}");
    assert_eq!(audit[0]["operation"], "PROFILE");
    assert_eq!(audit[1]["operation"], "PROFILE");
    assert_eq!(audit[2]["operation"], "ANALYZE");
    assert_eq!(audit[2]["details"]["tool"], "get_statistics");
    assert_eq!(
        hist["revisions"].as_array().unwrap().len(),
        1,
        "analytics must not create revisions"
    );

    // Analytics keeps the redo branch intact.
    s.call(
        "filter_rows",
        json!({"session_id": sid, "conditions": [{"column": "x", "operator": ">", "value": 1}]}),
    );
    let undone = s.call("undo", json!({"session_id": sid}));
    assert_eq!(undone["success"], true, "undo={undone}");
    s.call("get_statistics", json!({"session_id": sid}));
    let redone = s.call("redo", json!({"session_id": sid}));
    assert_eq!(redone["success"], true, "redo after analytics={redone}");

    // Analytics never writes a file, even with auto-save enabled.
    let target = dir.path().join("autosave.csv");
    let configured = s.call(
        "configure_auto_save",
        json!({"session_id": sid, "enabled": true, "mode": "after_operation",
               "strategy": "custom", "custom_path": target.to_string_lossy()}),
    );
    assert_eq!(configured["success"], true, "configure={configured}");
    let before = s.call("get_history", json!({"session_id": sid}))["revisions"]
        .as_array()
        .unwrap()
        .len();
    s.call("get_statistics", json!({"session_id": sid}));
    s.call("profile_data", json!({"session_id": sid}));
    let after = s.call("get_history", json!({"session_id": sid}))["revisions"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(before, after, "analytics must not add revisions");
    assert!(!target.exists(), "analytics must not write files");

    // clear_history drops the displayed audit trail.
    let cleared = s.call("clear_history", json!({"session_id": sid}));
    assert_eq!(cleared["success"], true, "clear={cleared}");
    let hist = s.call("get_history", json!({"session_id": sid}));
    assert!(hist["audit"].as_array().unwrap().is_empty());
}

#[test]
fn cancelled_load_keeps_previous_session_data() {
    let dir = tempfile::tempdir().unwrap();
    let csv = write_csv(dir.path(), "d.csv", SAMPLE);
    let mut s = Server::start();
    let sid = s.call("load_csv", json!({"file_path": csv.to_string_lossy()}))["session_id"]
        .as_str()
        .unwrap()
        .to_string();

    // A load large enough that the parser is still working when the
    // cancellation notification arrives.
    let mut content = String::from("id,value\n");
    for i in 0..500_000u32 {
        content.push_str(&format!("{i},{i}\n"));
    }
    let load_id = s.next_id;
    s.next_id += 1;
    s.send(json!({
        "jsonrpc": "2.0", "id": load_id, "method": "tools/call",
        "params": {"name": "load_csv_from_content", "arguments": {
            "content": content, "session_id": sid
        }}
    }));
    s.send(json!({
        "jsonrpc": "2.0", "method": "notifications/cancelled",
        "params": {"requestId": load_id, "reason": "test"}
    }));

    // Give the cancelled load time to finish so the next read sees the final
    // session state, not a snapshot taken while the parser was still running.
    std::thread::sleep(std::time::Duration::from_millis(300));

    // The cancelled response may be dropped; read until the next response.
    let info_id = s.next_id;
    s.next_id += 1;
    s.send(json!({
        "jsonrpc": "2.0", "id": info_id, "method": "tools/call",
        "params": {"name": "get_session_info", "arguments": {"session_id": sid}}
    }));
    let info = s.recv_response(info_id);
    let body = &info["result"]["structuredContent"];
    // The cancelled load never replaced the frame: the session keeps SAMPLE.
    assert_eq!(body["rows"].as_u64().unwrap(), 4, "info={body}");
    assert_eq!(body["revisions"].as_u64().unwrap(), 1, "info={body}");
    assert_eq!(body["column_names"], json!(["name", "dept", "salary"]));
}

#[test]
fn worksheet_management_tools_work_over_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Server::start();
    let created = s.call("create_excel", json!({"sheet_names": ["Data", "Notes"]}));
    assert_eq!(created["success"], true, "create={created}");
    let workbook_id = created["workbook"]["workbook_id"].as_str().unwrap();

    let listed = s.call("list_sheets", json!({"workbook_id": workbook_id}));
    assert_eq!(listed["success"], true, "list={listed}");
    assert_eq!(listed["result"]["sheets"][0]["position"], 1);
    let info = s.call(
        "get_sheet_info",
        json!({"workbook_id": workbook_id, "sheet_name": "Data"}),
    );
    assert_eq!(info["sheet"]["used_range"], serde_json::Value::Null);

    assert_eq!(
        s.call(
            "create_sheet",
            json!({"workbook_id": workbook_id, "sheet_name": "Audit"}),
        )["success"],
        true
    );
    assert_eq!(
        s.call(
            "rename_sheet",
            json!({"workbook_id": workbook_id, "old_name": "Audit", "new_name": "Log"}),
        )["success"],
        true
    );
    assert_eq!(
        s.call(
            "copy_sheet",
            json!({"workbook_id": workbook_id, "source_name": "Data", "new_name": "Data Copy"}),
        )["success"],
        true
    );
    assert_eq!(
        s.call(
            "move_sheet",
            json!({"workbook_id": workbook_id, "sheet_name": "Data Copy", "position": 1}),
        )["success"],
        true
    );
    assert_eq!(
        s.call(
            "set_sheet_visibility",
            json!({"workbook_id": workbook_id, "sheet_name": "Notes", "visibility": "very_hidden"}),
        )["success"],
        true
    );
    assert_eq!(
        s.call(
            "protect_sheet",
            json!({"workbook_id": workbook_id, "sheet_name": "Data Copy", "password": "secret"}),
        )["success"],
        true
    );
    let rejected = s.call(
        "unprotect_sheet",
        json!({"workbook_id": workbook_id, "sheet_name": "Data Copy", "password": "wrong"}),
    );
    assert_eq!(rejected["success"], false, "wrong password={rejected}");
    assert_eq!(
        s.call(
            "unprotect_sheet",
            json!({"workbook_id": workbook_id, "sheet_name": "Data Copy", "password": "secret"}),
        )["success"],
        true
    );
    assert_eq!(
        s.call(
            "delete_sheet",
            json!({"workbook_id": workbook_id, "sheet_name": "Log"}),
        )["success"],
        true
    );

    let path = dir.path().join("managed.xlsx");
    assert_eq!(
        s.call(
            "save_excel",
            json!({"workbook_id": workbook_id, "file_path": path.to_string_lossy()}),
        )["success"],
        true
    );
    assert_eq!(
        s.call("close_excel", json!({"workbook_id": workbook_id}))["closed"],
        true
    );
    let loaded = s.call("load_excel", json!({"file_path": path.to_string_lossy()}));
    assert_eq!(loaded["success"], true, "reload={loaded}");
    let reloaded_id = loaded["workbook"]["workbook_id"].as_str().unwrap();
    let reloaded_sheets = s.call("list_sheets", json!({"workbook_id": reloaded_id}));
    assert_eq!(reloaded_sheets["result"]["sheets"][0]["name"], "Data Copy");
    assert_eq!(
        reloaded_sheets["result"]["sheets"][2]["visibility"],
        "very_hidden"
    );
    assert_eq!(
        s.call("close_excel", json!({"workbook_id": reloaded_id}))["closed"],
        true
    );
}

#[test]
fn excel_preserving_save_keeps_the_chart_over_mcp() {
    use rust_xlsxwriter::{Chart, ChartType, Workbook};

    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("report.xlsx");
    {
        let mut workbook = Workbook::new();
        let data = workbook.add_worksheet();
        data.set_name("Data").unwrap();
        data.write_string(0, 0, "id").unwrap();
        data.write_number(1, 0, 1.0).unwrap();
        let mut chart = Chart::new(ChartType::Column);
        chart.add_series().set_values("Data!$A$2:$A$2");
        data.insert_chart(0, 2, &chart).unwrap();
        workbook.save(&source).unwrap();
    }

    let mut s = Server::start_in(Some(dir.path()));
    let loaded = s.call("load_excel", json!({"file_path": source.to_string_lossy()}));
    assert_eq!(loaded["success"], true, "load={loaded}");
    let id = loaded["workbook"]["workbook_id"].as_str().unwrap();

    let inspection = s.call("inspect_workbook_features", json!({"workbook_id": id}));
    assert_eq!(inspection["success"], true, "inspect={inspection}");
    assert!(
        inspection["inspection"]["summary"]["charts"]
            .as_u64()
            .unwrap()
            >= 1,
        "inspect={inspection}"
    );

    let written = s.call(
        "write_cell",
        json!({"workbook_id": id, "sheet_name": "Data", "cell": "A2", "value": 77}),
    );
    assert_eq!(written["success"], true, "write={written}");

    let preview = s.call("preview_excel_changes", json!({"workbook_id": id}));
    assert_eq!(preview["success"], true, "preview={preview}");
    assert_eq!(preview["preview"]["supported"], true, "preview={preview}");
    assert_eq!(preview["preview"]["changes"][0]["cell"], "A2");

    let fidelity = s.call("check_excel_fidelity", json!({"workbook_id": id}));
    assert_eq!(
        fidelity["fidelity"]["preservable"], true,
        "fidelity={fidelity}"
    );

    let output = dir.path().join("report-edited.xlsx");
    let saved = s.call(
        "save_excel_preserving_format",
        json!({"workbook_id": id, "file_path": output.to_string_lossy()}),
    );
    assert_eq!(saved["success"], true, "save={saved}");
    assert_eq!(saved["patched_cells"], 1, "save={saved}");
    assert!(output.exists(), "the preserving save must write the file");

    // A workbook created in memory has no source package to preserve.
    let created = s.call("create_excel", json!({"sheet_names": ["Sheet1"]}));
    let fresh_id = created["workbook"]["workbook_id"].as_str().unwrap();
    let refused = s.call(
        "inspect_workbook_features",
        json!({"workbook_id": fresh_id}),
    );
    assert_eq!(refused["success"], false, "fresh={refused}");
    assert_eq!(refused["code"], "not_preservable", "fresh={refused}");
}

#[test]
fn excel_range_and_session_bridge_over_mcp() {
    use rust_xlsxwriter::Workbook;

    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("sales.xlsx");
    {
        let mut workbook = Workbook::new();
        let sheet = workbook.add_worksheet();
        sheet.set_name("Sales").unwrap();
        sheet.write_string(0, 0, "region").unwrap();
        sheet.write_string(0, 1, "revenue").unwrap();
        sheet.write_string(1, 0, "North").unwrap();
        sheet.write_number(1, 1, 100.0).unwrap();
        sheet.write_string(2, 0, "South").unwrap();
        sheet.write_number(2, 1, 250.0).unwrap();
        workbook.save(&source).unwrap();
    }

    let mut s = Server::start_in(Some(dir.path()));
    let loaded = s.call("load_excel", json!({"file_path": source.to_string_lossy()}));
    assert_eq!(loaded["success"], true, "load={loaded}");
    let workbook_id = loaded["workbook"]["workbook_id"].as_str().unwrap();

    // Excel range -> CSV session.
    let bridged = s.call(
        "excel_range_to_session",
        json!({"workbook_id": workbook_id, "sheet_name": "Sales", "range": "A1:B3"}),
    );
    assert_eq!(bridged["success"], true, "bridge={bridged}");
    assert_eq!(bridged["rows"], 2);
    assert_eq!(bridged["column_names"], json!(["region", "revenue"]));
    let session_id = bridged["session_id"].as_str().unwrap();

    // The session behaves like any CSV session.
    let filtered = s.call(
        "filter_rows",
        json!({"session_id": session_id, "conditions": [{"column": "revenue", "operator": ">", "value": 150}]}),
    );
    assert_eq!(filtered["success"], true, "filter={filtered}");

    // CSV session -> Excel range in a second sheet, without saving.
    // The filter above committed, so the session now holds only the South row.
    let created = s.call(
        "create_sheet",
        json!({"workbook_id": workbook_id, "sheet_name": "Summary"}),
    );
    assert_eq!(created["success"], true, "create_sheet={created}");
    let written = s.call(
        "session_to_excel_range",
        json!({
            "session_id": session_id,
            "workbook_id": workbook_id,
            "sheet_name": "Summary",
            "start_cell": "A1",
        }),
    );
    assert_eq!(written["success"], true, "write={written}");
    assert_eq!(written["saved"], false);
    // Header row plus the single filtered data row, two columns each.
    assert_eq!(written["cells_written"], 4);

    let read_back = s.call(
        "read_range",
        json!({"workbook_id": workbook_id, "sheet_name": "Summary", "range": "A1:B2"}),
    );
    assert_eq!(read_back["result"]["rows"][0][0]["value"], "region");
    assert_eq!(read_back["result"]["rows"][1][0]["value"], "South");

    // header=false at A1 is rejected; the sheet is untouched.
    let rejected = s.call(
        "session_to_excel_range",
        json!({
            "session_id": session_id,
            "workbook_id": workbook_id,
            "sheet_name": "Summary",
            "start_cell": "A1",
            "include_header": false,
        }),
    );
    assert_eq!(rejected["success"], false, "rejected={rejected}");
    assert_eq!(rejected["code"], "invalid_reference");
}

#[test]
fn combine_and_split_excel_over_mcp() {
    use rust_xlsxwriter::Workbook;

    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("jan.xlsx");
    let second = dir.path().join("feb.xlsx");
    for (path, rows) in [
        (&first, [("North", 100.0), ("South", 250.0)]),
        (&second, [("North", 300.0), ("East", 400.0)]),
    ] {
        let mut workbook = Workbook::new();
        let sheet = workbook.add_worksheet();
        sheet.set_name("Sales").unwrap();
        sheet.write_string(0, 0, "region").unwrap();
        sheet.write_string(0, 1, "revenue").unwrap();
        for (index, (region, revenue)) in rows.iter().enumerate() {
            sheet.write_string(index as u32 + 1, 0, *region).unwrap();
            sheet.write_number(index as u32 + 1, 1, *revenue).unwrap();
        }
        workbook.save(path).unwrap();
    }

    let mut s = Server::start_in(Some(dir.path()));

    // combine_excel_files stacks the same sheet of several workbooks.
    let combined = s.call(
        "combine_excel_files",
        json!({
            "file_paths": [first.to_string_lossy(), second.to_string_lossy()],
            "sheet_name": "Sales",
        }),
    );
    assert_eq!(combined["success"], true, "combine={combined}");
    assert_eq!(combined["rows"], 4);
    assert_eq!(combined["column_names"], json!(["region", "revenue"]));
    let session_id = combined["session_id"].as_str().unwrap();

    // combine_excel_sheets stacks sheets of one workbook.
    let loaded = s.call("load_excel", json!({"file_path": first.to_string_lossy()}));
    let workbook_id = loaded["workbook"]["workbook_id"].as_str().unwrap();
    s.call(
        "copy_sheet",
        json!({"workbook_id": workbook_id, "source_name": "Sales", "new_name": "Sales2"}),
    );
    let sheets = s.call(
        "combine_excel_sheets",
        json!({"workbook_id": workbook_id, "sheet_names": ["Sales", "Sales2"]}),
    );
    assert_eq!(sheets["success"], true, "sheets={sheets}");
    assert_eq!(sheets["rows"], 4);

    // split_excel_by_column previews first, then writes one file per group.
    let out_dir = dir.path().join("split");
    let preview = s.call(
        "split_excel_by_column",
        json!({
            "session_id": session_id,
            "column": "region",
            "output_dir": out_dir.to_string_lossy(),
        }),
    );
    assert_eq!(preview["success"], true, "preview={preview}");
    assert_eq!(preview["dry_run"], true);
    assert_eq!(preview["group_count"], 3);
    assert!(!out_dir.exists(), "a dry run must not create files");

    let written = s.call(
        "split_excel_by_column",
        json!({
            "session_id": session_id,
            "column": "region",
            "output_dir": out_dir.to_string_lossy(),
            "dry_run": false,
        }),
    );
    assert_eq!(written["success"], true, "written={written}");
    assert_eq!(written["file_count"], 3);
    assert!(out_dir.join("North.xlsx").exists());
    assert!(out_dir.join("South.xlsx").exists());
    assert!(out_dir.join("East.xlsx").exists());
}

#[test]
fn query_sql_runs_read_only_queries_over_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let sales = dir.path().join("sales.csv");
    std::fs::write(&sales, "region,revenue\nNorth,100\nSouth,250\nNorth,300\n").unwrap();
    let mut s = Server::start_in(Some(dir.path()));

    let loaded = s.call("load_csv", json!({"file_path": sales.to_string_lossy()}));
    assert_eq!(loaded["success"], true, "load={loaded}");
    let session_id = loaded["session_id"].as_str().unwrap();

    // Preview only: the source session is untouched.
    let preview = s.call(
        "query_sql",
        json!({
            "tables": {"sales": session_id},
            "query": "SELECT region, SUM(revenue) AS total FROM sales GROUP BY region ORDER BY region",
        }),
    );
    assert_eq!(preview["success"], true, "preview={preview}");
    assert_eq!(preview["rows"], 2);
    assert_eq!(preview["column_names"], json!(["region", "total"]));
    assert_eq!(preview["created_session"], false);
    assert!(preview["session_id"].is_null());

    // create_session stores the result in a new session.
    let created = s.call(
        "query_sql",
        json!({
            "tables": {"sales": session_id},
            "query": "SELECT region, SUM(revenue) AS total FROM sales GROUP BY region ORDER BY region",
            "create_session": true,
        }),
    );
    assert_eq!(created["success"], true, "created={created}");
    assert_eq!(created["created_session"], true);
    let result_id = created["session_id"].as_str().unwrap();
    assert_ne!(result_id, session_id);
    let stats = s.call("get_statistics", json!({"session_id": result_id}));
    assert_eq!(stats["success"], true, "stats={stats}");

    // Writes, unknown tables and unknown functions are rejected.
    let delete = s.call(
        "query_sql",
        json!({"tables": {"sales": session_id}, "query": "DELETE FROM sales"}),
    );
    assert_eq!(delete["success"], false, "delete={delete}");
    assert_eq!(delete["code"], "forbidden_sql");

    let unknown = s.call(
        "query_sql",
        json!({"tables": {"sales": session_id}, "query": "SELECT * FROM other"}),
    );
    assert_eq!(unknown["code"], "unknown_table", "unknown={unknown}");

    let function = s.call(
        "query_sql",
        json!({
            "tables": {"sales": session_id},
            "query": "SELECT read_csv('x') FROM sales",
        }),
    );
    assert_eq!(function["code"], "forbidden_sql", "function={function}");

    // The source session still has its original three rows.
    let source = s.call("get_statistics", json!({"session_id": session_id}));
    assert_eq!(source["total_rows"], 3, "source={source}");
}

#[test]
fn table_transforms_and_row_crud_over_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let sales = dir.path().join("sales.csv");
    std::fs::write(
        &sales,
        "region,month,revenue\nNorth,jan,100\nSouth,jan,250\nNorth,feb,300\n",
    )
    .unwrap();
    let mut s = Server::start_in(Some(dir.path()));

    let loaded = s.call("load_csv", json!({"file_path": sales.to_string_lossy()}));
    let session_id = loaded["session_id"].as_str().unwrap().to_string();

    // concat_sessions stacks two sessions.
    let concat = s.call(
        "concat_sessions",
        json!({"session_ids": [session_id.clone(), session_id.clone()]}),
    );
    assert_eq!(concat["success"], true, "concat={concat}");
    assert_eq!(concat["rows"], 6);

    // unpivot_table turns wide into long.
    let unpivot = s.call(
        "unpivot_table",
        json!({
            "session_id": session_id,
            "id_columns": ["region", "month"],
            "value_columns": ["revenue"],
        }),
    );
    assert_eq!(unpivot["success"], true, "unpivot={unpivot}");
    assert_eq!(unpivot["rows"], 3);
    assert_eq!(
        unpivot["columns"],
        json!(["region", "month", "variable", "value"])
    );

    // split_session makes one session per region value.
    let split = s.call(
        "split_session",
        json!({"session_id": session_id, "column": "region"}),
    );
    assert_eq!(split["success"], true, "split={split}");
    assert_eq!(split["group_count"], 2);

    // transpose_data swaps rows and columns.
    let transpose = s.call(
        "transpose_data",
        json!({"session_id": session_id, "keep_names_as": "field"}),
    );
    assert_eq!(transpose["success"], true, "transpose={transpose}");
    assert_eq!(transpose["rows"], 3);

    // Row CRUD mutates the session through the commit path.
    let inserted = s.call(
        "insert_rows",
        json!({"session_id": session_id, "rows": [{"region": "East", "month": "mar", "revenue": 50}]}),
    );
    assert_eq!(inserted["success"], true, "insert={inserted}");
    assert_eq!(inserted["rows"], 4);

    let updated = s.call(
        "update_rows",
        json!({
            "session_id": session_id,
            "conditions": [{"column": "region", "operator": "==", "value": "North"}],
            "updates": {"revenue": 999},
        }),
    );
    assert_eq!(updated["success"], true, "update={updated}");

    let deleted = s.call(
        "delete_rows",
        json!({
            "session_id": session_id,
            "conditions": [{"column": "region", "operator": "==", "value": "South"}],
        }),
    );
    assert_eq!(deleted["success"], true, "delete={deleted}");
    assert_eq!(deleted["rows"], 3);

    let upserted = s.call(
        "upsert_rows",
        json!({
            "session_id": session_id,
            "rows": [{"region": "East", "month": "apr", "revenue": 75}],
            "key_columns": ["region"],
        }),
    );
    assert_eq!(upserted["success"], true, "upsert={upserted}");
    // East existed (inserted above) so it was replaced, not duplicated.
    assert_eq!(upserted["rows"], 3);

    // Undo restores the pre-upsert state: one mutation, one step.
    let undone = s.call("undo", json!({"session_id": session_id}));
    assert_eq!(undone["success"], true, "undo={undone}");
}

#[test]
fn validate_excel_reports_openable_workbooks_and_rejects_broken_files() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Server::start();

    // Build a real workbook through the session tools, then validate the file.
    let created = s.call("create_excel", json!({"sheet_names": ["Data"]}));
    let workbook_id = created["workbook"]["workbook_id"].as_str().unwrap();
    assert_eq!(
        s.call(
            "write_cell",
            json!({"workbook_id": workbook_id, "sheet_name": "Data", "cell": "A1", "value": "id"}),
        )["success"],
        true
    );
    assert_eq!(
        s.call(
            "write_cell",
            json!({"workbook_id": workbook_id, "sheet_name": "Data", "cell": "A2", "value": 7}),
        )["success"],
        true
    );
    let path = dir.path().join("valid.xlsx");
    assert_eq!(
        s.call(
            "save_excel",
            json!({"workbook_id": workbook_id, "file_path": path.to_string_lossy()}),
        )["success"],
        true
    );

    let report = s.call(
        "validate_excel",
        json!({"file_path": path.to_string_lossy()}),
    );
    assert_eq!(report["success"], true, "validate={report}");
    assert_eq!(report["report"]["openable"], true);
    assert_eq!(report["report"]["sheet_count"], 1);
    assert_eq!(report["report"]["sheets"][0]["name"], "Data");
    assert_eq!(report["report"]["sheets"][0]["used_range"], "A1:A2");

    // A file that is not an XLSX package is reported, not crashed on.
    let garbage = dir.path().join("garbage.xlsx");
    std::fs::write(&garbage, b"not a zip package").unwrap();
    let broken = s.call(
        "validate_excel",
        json!({"file_path": garbage.to_string_lossy()}),
    );
    assert_eq!(broken["success"], false, "broken={broken}");
    assert_eq!(broken["code"], "excel_read_error");

    // A missing path keeps the stable io_error code.
    let missing = dir.path().join("missing.xlsx");
    let absent = s.call(
        "validate_excel",
        json!({"file_path": missing.to_string_lossy()}),
    );
    assert_eq!(absent["success"], false, "absent={absent}");
    assert_eq!(absent["code"], "io_error");
}

#[test]
fn cell_and_range_tools_work_over_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Server::start();
    let created = s.call("create_excel", json!({"sheet_names": ["Data"]}));
    let workbook_id = created["workbook"]["workbook_id"].as_str().unwrap();
    assert_eq!(
        s.call(
            "write_range",
            json!({"workbook_id": workbook_id, "sheet_name": "Data", "range": "A1:B3", "values": [["name", "amount"], ["alpha", 10], ["beta", 20]]})
        )["success"],
        true
    );
    let read = s.call(
        "read_cell",
        json!({"workbook_id": workbook_id, "sheet_name": "Data", "cell": "B3"}),
    );
    assert_eq!(read["result"]["value"].as_f64(), Some(20.0));
    assert_eq!(s.call("write_cell", json!({"workbook_id": workbook_id, "sheet_name": "Data", "cell": "B4", "value": 30, "formula": "=SUM(B2:B3)"}))["success"], true);
    let range = s.call(
        "read_range",
        json!({"workbook_id": workbook_id, "sheet_name": "Data", "range": "A1:B4"}),
    );
    assert_eq!(range["result"]["row_count"], 4);
    assert_eq!(range["result"]["rows"][3][1]["formula"], "=SUM(B2:B3)");

    let found = s.call(
        "find_cells",
        json!({"workbook_id": workbook_id, "sheet_name": "Data", "search": "^alp", "regex": true}),
    );
    assert_eq!(found["result"]["matches"][0]["cell"], "A2");
    assert_eq!(s.call("replace_cells", json!({"workbook_id": workbook_id, "sheet_name": "Data", "search": "beta", "replacement": "gamma"}))["result"]["replacements"], 1);
    assert_eq!(s.call("copy_range", json!({"workbook_id": workbook_id, "sheet_name": "Data", "range": "A2:B3", "destination_cell": "D2"}))["success"], true);
    assert_eq!(s.call("move_range", json!({"workbook_id": workbook_id, "sheet_name": "Data", "range": "D2:E3", "destination_cell": "G2"}))["success"], true);
    assert_eq!(
        s.call(
            "merge_cells",
            json!({"workbook_id": workbook_id, "sheet_name": "Data", "range": "A6:B6"})
        )["success"],
        true
    );
    assert_eq!(
        s.call(
            "unmerge_cells",
            json!({"workbook_id": workbook_id, "sheet_name": "Data", "range": "A6:B6"})
        )["success"],
        true
    );
    assert_eq!(
        s.call(
            "get_used_range",
            json!({"workbook_id": workbook_id, "sheet_name": "Data"})
        )["result"]["used_range"],
        "A1:H4"
    );
    assert_eq!(s.call("clear_range", json!({"workbook_id": workbook_id, "sheet_name": "Data", "range": "A2:B2", "clear_formatting": true}))["success"], true);
    assert_eq!(
        s.call(
            "merge_cells",
            json!({"workbook_id": workbook_id, "sheet_name": "Data", "range": "A6:B6"})
        )["success"],
        true
    );

    let path = dir.path().join("cells.xlsx");
    assert_eq!(
        s.call(
            "save_excel",
            json!({"workbook_id": workbook_id, "file_path": path.to_string_lossy()})
        )["success"],
        true
    );
    assert_eq!(
        s.call("close_excel", json!({"workbook_id": workbook_id}))["closed"],
        true
    );
    let loaded = s.call("load_excel", json!({"file_path": path.to_string_lossy()}));
    let loaded_id = loaded["workbook"]["workbook_id"].as_str().unwrap();
    let formula = s.call(
        "read_cell",
        json!({"workbook_id": loaded_id, "sheet_name": "Data", "cell": "B4"}),
    );
    assert_eq!(formula["result"]["formula"], "=SUM(B2:B3)");
    assert_eq!(
        s.call(
            "unmerge_cells",
            json!({"workbook_id": loaded_id, "sheet_name": "Data", "range": "A6:B6"})
        )["success"],
        true
    );
    assert_eq!(
        s.call("close_excel", json!({"workbook_id": loaded_id}))["closed"],
        true
    );
}

#[test]
fn row_and_column_tools_work_over_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Server::start();
    let created = s.call("create_excel", json!({"sheet_names": ["Data"]}));
    let workbook_id = created["workbook"]["workbook_id"].as_str().unwrap();
    assert_eq!(s.call("write_range", json!({"workbook_id":workbook_id,"sheet_name":"Data","range":"A1:B3","values":[["name","amount"],["alpha",10],["beta",20]]}))["success"], true);

    assert_eq!(
        s.call(
            "insert_excel_rows",
            json!({"workbook_id":workbook_id,"sheet_name":"Data","start":3,"count":1})
        )["success"],
        true
    );
    assert_eq!(
        s.call(
            "read_cell",
            json!({"workbook_id":workbook_id,"sheet_name":"Data","cell":"B4"})
        )["result"]["value"],
        20
    );
    assert_eq!(
        s.call(
            "delete_excel_rows",
            json!({"workbook_id":workbook_id,"sheet_name":"Data","start":3,"count":1})
        )["success"],
        true
    );
    assert_eq!(
        s.call(
            "read_cell",
            json!({"workbook_id":workbook_id,"sheet_name":"Data","cell":"B3"})
        )["result"]["value"],
        20
    );

    assert_eq!(
        s.call(
            "insert_excel_columns",
            json!({"workbook_id":workbook_id,"sheet_name":"Data","start":2,"count":1})
        )["success"],
        true
    );
    assert_eq!(
        s.call(
            "read_cell",
            json!({"workbook_id":workbook_id,"sheet_name":"Data","cell":"C3"})
        )["result"]["value"],
        20
    );
    assert_eq!(
        s.call(
            "delete_excel_columns",
            json!({"workbook_id":workbook_id,"sheet_name":"Data","start":2,"count":1})
        )["success"],
        true
    );
    assert_eq!(
        s.call(
            "read_cell",
            json!({"workbook_id":workbook_id,"sheet_name":"Data","cell":"B3"})
        )["result"]["value"],
        20
    );

    for (tool, args) in [
        (
            "set_row_height",
            json!({"workbook_id":workbook_id,"sheet_name":"Data","row":2,"height":24}),
        ),
        (
            "set_column_width",
            json!({"workbook_id":workbook_id,"sheet_name":"Data","column":2,"width":18}),
        ),
        (
            "set_row_visibility",
            json!({"workbook_id":workbook_id,"sheet_name":"Data","row":3,"hidden":true}),
        ),
        (
            "set_column_visibility",
            json!({"workbook_id":workbook_id,"sheet_name":"Data","column":2,"hidden":true}),
        ),
    ] {
        assert_eq!(s.call(tool, args)["success"], true, "tool={tool}");
    }
    let path = dir.path().join("dimensions.xlsx");
    assert_eq!(
        s.call(
            "save_excel",
            json!({"workbook_id":workbook_id,"file_path":path.to_string_lossy()})
        )["success"],
        true
    );
    assert_eq!(
        s.call("close_excel", json!({"workbook_id":workbook_id}))["closed"],
        true
    );
    let loaded = s.call("load_excel", json!({"file_path":path.to_string_lossy()}));
    assert_eq!(loaded["success"], true, "load response={loaded}");
}

#[test]
fn formatting_and_layout_tools_work_over_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Server::start();
    let created = s.call("create_excel", json!({"sheet_names":["Report"]}));
    let workbook_id = created["workbook"]["workbook_id"].as_str().unwrap();
    assert_eq!(s.call("write_range",json!({"workbook_id":workbook_id,"sheet_name":"Report","range":"A1:B3","values":[["Item","Rate"],["alpha",0.25],["beta",0.8]]}))["success"],true);
    assert_eq!(s.call("format_range",json!({"workbook_id":workbook_id,"sheet_name":"Report","range":"A1:B1","bold":true,"font_name":"Arial","font_size":12,"font_color":"#FFFFFF","background_color":"#224466","border":"thin","border_color":"#000000","alignment":"center","wrap_text":true}))["success"],true);
    let format = s.call(
        "get_cell_format",
        json!({"workbook_id":workbook_id,"sheet_name":"Report","cell":"A1"}),
    );
    assert_eq!(format["result"]["bold"], true);
    assert_eq!(s.call("set_number_format",json!({"workbook_id":workbook_id,"sheet_name":"Report","range":"B2:B3","number_format":"0.00%"}))["success"],true);
    assert_eq!(
        s.call(
            "get_cell_format",
            json!({"workbook_id":workbook_id,"sheet_name":"Report","cell":"B2"})
        )["result"]["number_format"],
        "0.00%"
    );
    assert_eq!(
        s.call(
            "auto_fit_columns",
            json!({"workbook_id":workbook_id,"sheet_name":"Report"})
        )["success"],
        true
    );
    assert_eq!(s.call("set_conditional_formatting",json!({"workbook_id":workbook_id,"sheet_name":"Report","range":"B2:B3","operator":"greater_than","value":0.5,"background_color":"#00FF00","bold":true}))["success"],true);
    assert_eq!(
        s.call(
            "set_freeze_panes",
            json!({"workbook_id":workbook_id,"sheet_name":"Report","rows":1,"columns":1})
        )["success"],
        true
    );
    assert_eq!(s.call("set_page_layout",json!({"workbook_id":workbook_id,"sheet_name":"Report","paper_size":"a4","orientation":"landscape","left_margin":0.5,"right_margin":0.5,"top_margin":0.6,"bottom_margin":0.6}))["success"],true);
    assert_eq!(
        s.call(
            "set_print_area",
            json!({"workbook_id":workbook_id,"sheet_name":"Report","range":"A1:B3"})
        )["success"],
        true
    );
    assert_eq!(
        s.call(
            "format_range",
            json!({"workbook_id":workbook_id,"sheet_name":"Report","range":"D6","bold":true})
        )["success"],
        true
    );
    let path = dir.path().join("layout.xlsx");
    assert_eq!(
        s.call(
            "save_excel",
            json!({"workbook_id":workbook_id,"file_path":path.to_string_lossy()})
        )["success"],
        true
    );
    assert_eq!(
        s.call("close_excel", json!({"workbook_id":workbook_id}))["closed"],
        true
    );
    let loaded = s.call("load_excel", json!({"file_path":path.to_string_lossy()}));
    assert_eq!(loaded["success"], true, "load response={loaded}");
    let loaded_id = loaded["workbook"]["workbook_id"].as_str().unwrap();
    let loaded_format = s.call(
        "get_cell_format",
        json!({"workbook_id":loaded_id,"sheet_name":"Report","cell":"A1"}),
    )["result"]
        .clone();
    assert_eq!(loaded_format["bold"], true);
    assert_eq!(loaded_format["font_name"], "Arial");
    assert_eq!(loaded_format["font_size"], 12.0);
    assert_eq!(loaded_format["border"], "thin");
    assert_eq!(loaded_format["alignment"], "center");
    assert_eq!(loaded_format["wrap_text"], true);
    assert_eq!(
        s.call(
            "get_cell_format",
            json!({"workbook_id":loaded_id,"sheet_name":"Report","cell":"D6"})
        )["result"]["bold"],
        true
    );
    assert_eq!(
        s.call("close_excel", json!({"workbook_id":loaded_id}))["closed"],
        true
    );
}

#[test]
fn formula_tools_work_over_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Server::start();
    let created = s.call("create_excel", json!({"sheet_names":["Calc"]}));
    let workbook_id = created["workbook"]["workbook_id"].as_str().unwrap();
    assert_eq!(s.call("write_range",json!({"workbook_id":workbook_id,"sheet_name":"Calc","range":"A1:B3","values":[["x","y"],[2,3],[4,5]]}))["success"],true);
    assert_eq!(s.call("set_formula",json!({"workbook_id":workbook_id,"sheet_name":"Calc","range":"C2:C3","formula":"=A2+B2"}))["success"],true);
    assert_eq!(s.call("set_formula",json!({"workbook_id":workbook_id,"sheet_name":"Calc","range":"D2","formula":"SUM(A2:B3)"}))["success"],true);
    assert_eq!(s.call("write_range",json!({"workbook_id":workbook_id,"sheet_name":"Calc","range":"A4:B5","values":[[6,7],[8,9]]}))["success"],true);
    assert_eq!(s.call("fill_formula",json!({"workbook_id":workbook_id,"sheet_name":"Calc","source_cell":"C2","destination_range":"C4:C5"}))["success"],true);
    let formulas = s.call(
        "get_formulas",
        json!({"workbook_id":workbook_id,"sheet_name":"Calc","range":"C2:C5"}),
    );
    assert_eq!(formulas["result"]["count"], 4);
    assert_eq!(formulas["result"]["formulas"][1]["formula"], "=A3+B3");
    assert_eq!(
        s.call("validate_formulas", json!({"workbook_id":workbook_id}))["result"]["valid"],
        true
    );
    let dependencies = s.call(
        "get_formula_dependencies",
        json!({"workbook_id":workbook_id,"sheet_name":"Calc","cell":"C2"}),
    );
    assert_eq!(dependencies["result"]["dependencies"][0]["cell"], "A2");
    assert_eq!(
        dependencies["result"]["dependents"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    let dependent = s.call(
        "get_formula_dependencies",
        json!({"workbook_id":workbook_id,"sheet_name":"Calc","cell":"A2"}),
    );
    assert_eq!(
        dependent["result"]["dependents"][0]["cell"], "C2",
        "dependent response={dependent}"
    );
    let calculated = s.call("calculate_workbook", json!({"workbook_id":workbook_id}));
    assert_eq!(
        calculated["success"], true,
        "calculate response={calculated}"
    );
    assert_eq!(
        s.call(
            "read_cell",
            json!({"workbook_id":workbook_id,"sheet_name":"Calc","cell":"C2"})
        )["result"]["value"],
        5.0
    );
    assert_eq!(
        s.call(
            "read_cell",
            json!({"workbook_id":workbook_id,"sheet_name":"Calc","cell":"D2"})
        )["result"]["value"],
        14.0
    );
    assert_eq!(s.call("set_formula",json!({"workbook_id":workbook_id,"sheet_name":"Calc","range":"E2","formula":"=UNKNOWN(1)"}))["success"],false);

    let path = dir.path().join("formulas.xlsx");
    assert_eq!(
        s.call(
            "save_excel",
            json!({"workbook_id":workbook_id,"file_path":path.to_string_lossy()})
        )["success"],
        true
    );
    assert_eq!(
        s.call("close_excel", json!({"workbook_id":workbook_id}))["closed"],
        true
    );
    let loaded = s.call("load_excel", json!({"file_path":path.to_string_lossy()}));
    let loaded_id = loaded["workbook"]["workbook_id"].as_str().unwrap();
    assert_eq!(
        s.call(
            "get_formulas",
            json!({"workbook_id":loaded_id,"sheet_name":"Calc"})
        )["result"]["count"],
        5
    );
    assert_eq!(
        s.call(
            "set_formula",
            json!({"workbook_id":loaded_id,"sheet_name":"Calc","range":"F2","formula":"=G2"})
        )["success"],
        true
    );
    assert_eq!(
        s.call(
            "set_formula",
            json!({"workbook_id":loaded_id,"sheet_name":"Calc","range":"G2","formula":"=F2"})
        )["success"],
        true
    );
    assert_eq!(
        s.call(
            "validate_formulas",
            json!({"workbook_id":loaded_id,"sheet_name":"Calc"})
        )["result"]["valid"],
        false
    );
    let cycle = s.call(
        "calculate_workbook",
        json!({"workbook_id":loaded_id,"sheet_name":"Calc"}),
    );
    assert_eq!(cycle["success"], false);
    assert_eq!(
        s.call("close_excel", json!({"workbook_id":loaded_id}))["closed"],
        true
    );
}

#[test]
fn structured_json_and_xml_tools_work_over_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let json_path = dir.path().join("report.json");
    std::fs::write(
        &json_path,
        r#"{"Report":{"Layout":{"items":[{"id":1,"name":"a"},{"id":2,"name":"b"}]}}}"#,
    )
    .unwrap();
    let xml_path = dir.path().join("layout.xml");
    std::fs::write(
        &xml_path,
        "<Report><Layout><Item id=\"1\">First</Item></Layout></Report>",
    )
    .unwrap();
    let mut s = Server::start_in(Some(dir.path()));
    let json_arg = json_path.to_string_lossy().to_string();
    let xml_arg = xml_path.to_string_lossy().to_string();

    let read = s.call(
        "read_json",
        json!({"file_path": json_arg, "pointer": "/Report/Layout"}),
    );
    assert_eq!(read["success"], true, "read={read}");
    assert_eq!(read["type"], "object");

    let query = s.call(
        "query_json",
        json!({"file_path": json_arg, "query": "$..name"}),
    );
    assert_eq!(query["success"], true, "query={query}");
    assert_eq!(query["count"], 2);

    let patch = s.call(
        "patch_json",
        json!({
            "file_path": json_arg,
            "operations": [
                {"op": "add", "path": "/Report/Layout/count", "value": null},
                {"op": "replace", "path": "/Report/Layout/items/0/name", "value": "z"}
            ],
            "dry_run": false
        }),
    );
    assert_eq!(patch["success"], true, "patch={patch}");
    assert_eq!(patch["applied"], true);
    let saved = std::fs::read_to_string(&json_path).unwrap();
    assert!(saved.contains("\"count\":null"), "saved={saved}");
    assert!(saved.contains("\"name\":\"z\""), "saved={saved}");

    let validate = s.call("validate_json", json!({"file_path": json_arg}));
    assert_eq!(validate["valid"], true, "validate={validate}");

    let format = s.call(
        "format_json",
        json!({"file_path": json_arg, "indent": 0, "dry_run": true}),
    );
    assert_eq!(format["success"], true, "format={format}");

    let diff = s.call(
        "diff_json",
        json!({"left_path": json_arg, "right_path": json_arg}),
    );
    assert_eq!(diff["identical"], true, "diff={diff}");

    let xml = s.call("read_xml", json!({"file_path": xml_arg, "path": "//Item"}));
    assert_eq!(xml["success"], true, "read_xml={xml}");
    assert_eq!(xml["count"], 1);
    assert_eq!(xml["nodes"][0]["path"], "/Report[1]/Layout[1]/Item[1]");

    let xml_patch = s.call(
        "patch_xml",
        json!({
            "file_path": xml_arg,
            "operations": [{"op": "set_text", "path": "//Item", "value": "Updated"}],
            "dry_run": false
        }),
    );
    assert_eq!(xml_patch["success"], true, "patch_xml={xml_patch}");
    assert_eq!(xml_patch["applied"], true);
    assert!(std::fs::read_to_string(&xml_path)
        .unwrap()
        .contains(">Updated<"));
}

#[test]
fn resource_and_metrics_tools_work_over_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let csv = dir.path().join("data.csv");
    std::fs::write(&csv, "name,dept\nAn,Eng\nBinh,Eng\nChi,Sales\n").unwrap();
    // A concurrency limit of 1 exercises the heavy-operation permit on load.
    let mut s = Server::start_with_env(dir.path(), &[("FILE_MAX_CONCURRENT_OPERATIONS", "1")]);

    let loaded = s.call("load_csv", json!({"file_path": csv.to_string_lossy()}));
    assert_eq!(loaded["success"], true, "load={loaded}");
    let session_id = loaded["session_id"].as_str().unwrap().to_string();

    // A mutation so history and revisions are non-trivial.
    let filtered = s.call(
        "filter_rows",
        json!({
            "session_id": session_id,
            "conditions": [{"column": "dept", "operator": "==", "value": "Eng"}]
        }),
    );
    assert_eq!(filtered["success"], true, "filter={filtered}");

    let memory = s.call("get_memory_usage", json!({}));
    assert_eq!(memory["success"], true, "memory={memory}");
    assert!(
        memory["rss_bytes"].as_u64().unwrap() > 0,
        "rss_bytes must be measured: {memory}"
    );
    assert!(
        memory["rss_peak_bytes"].as_u64().unwrap() > 0,
        "rss_peak_bytes must be measured: {memory}"
    );
    let sessions = memory["sessions"].as_array().unwrap();
    let row = sessions
        .iter()
        .find(|row| row["session_id"] == session_id.as_str())
        .expect("loaded session must appear in memory usage");
    assert_eq!(row["rows"], 2, "filtered frame has 2 rows: {row}");
    assert_eq!(row["columns"], 2);

    let resources = s.call("get_session_resources", json!({"session_id": session_id}));
    assert_eq!(resources["success"], true, "resources={resources}");
    assert_eq!(resources["rows"], 2);
    assert_eq!(resources["columns"], 2);
    assert!(
        resources["history_entries"].as_u64().unwrap() >= 2,
        "load + filter are two revisions: {resources}"
    );
    assert!(
        resources["current_revision"].as_str().is_some(),
        "the current revision is reported: {resources}"
    );

    // Metrics are recorded per call, so the two calls above must be counted.
    let metrics = s.call("get_server_metrics", json!({"limit": 100}));
    assert_eq!(metrics["success"], true, "metrics={metrics}");
    let tools = metrics["tools"].as_array().unwrap();
    let load_row = tools
        .iter()
        .find(|row| row["name"] == "load_csv")
        .expect("load_csv must be counted");
    assert!(load_row["calls"].as_u64().unwrap() >= 1, "{load_row}");
    assert_eq!(load_row["errors"], 0, "{load_row}");
    assert!(metrics["total_calls"].as_u64().unwrap() >= 2, "{metrics}");
    assert!(metrics["uptime_seconds"].as_u64().is_some(), "{metrics}");

    // A failing call is counted as an error.
    let failed = s.call("get_session_resources", json!({"session_id": "missing"}));
    assert_eq!(failed["success"], false, "failed={failed}");
    let metrics = s.call("get_server_metrics", json!({"limit": 100}));
    let resources_row = metrics["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == "get_session_resources")
        .expect("get_session_resources must be counted")
        .clone();
    assert!(
        resources_row["errors"].as_u64().unwrap() >= 1,
        "{resources_row}"
    );
}

#[test]
fn session_memory_budget_rejects_oversized_load() {
    let dir = tempfile::tempdir().unwrap();
    let csv = dir.path().join("big.csv");
    let mut content = String::from("id,label\n");
    for row in 0..200_000 {
        content.push_str(&format!("{row},label-{row}\n"));
    }
    std::fs::write(&csv, content).unwrap();

    // 1 MiB budget: the parsed frame is well above it.
    let mut s = Server::start_with_env(dir.path(), &[("CSV_MAX_SESSION_MEMORY_MB", "1")]);
    let rejected = s.call("load_csv", json!({"file_path": csv.to_string_lossy()}));
    assert_eq!(rejected["success"], false, "rejected={rejected}");
    assert_eq!(rejected["code"], "memory_budget_exceeded", "{rejected}");

    // No session is left behind by the rejected load.
    let memory = s.call("get_memory_usage", json!({}));
    assert_eq!(memory["sessions"].as_array().unwrap().len(), 0, "{memory}");

    // A generous budget accepts the same file.
    let mut generous = Server::start_with_env(dir.path(), &[("CSV_MAX_SESSION_MEMORY_MB", "512")]);
    let accepted = generous.call("load_csv", json!({"file_path": csv.to_string_lossy()}));
    assert_eq!(accepted["success"], true, "accepted={accepted}");
}

#[test]
fn join_forecast_rejects_oversized_join_before_running() {
    let dir = tempfile::tempdir().unwrap();
    let left_csv = dir.path().join("left.csv");
    let right_csv = dir.path().join("right.csv");
    // Duplicate keys on both sides: a many-to-many join grows past the limit.
    std::fs::write(&left_csv, "k,v\n1,a\n1,b\n1,c\n").unwrap();
    std::fs::write(&right_csv, "k,w\n1,x\n1,y\n1,z\n").unwrap();

    let mut s = Server::start_in(Some(dir.path()));
    let left = s.call("load_csv", json!({"file_path": left_csv.to_string_lossy()}));
    let right = s.call(
        "load_csv",
        json!({"file_path": right_csv.to_string_lossy()}),
    );
    assert_eq!(left["success"], true);
    assert_eq!(right["success"], true);

    // 3x3 = 9 rows, above the 5-row limit: rejected by the forecast.
    let joined = s.call(
        "join_sessions",
        json!({
            "left_session_id": left["session_id"],
            "right_session_id": right["session_id"],
            "left_on": ["k"],
            "right_on": ["k"],
            "max_rows": 5
        }),
    );
    assert_eq!(joined["success"], false, "joined={joined}");
    assert_eq!(joined["code"], "result_too_large", "{joined}");
    assert!(
        joined["error"].as_str().unwrap().contains("estimated"),
        "the forecast must reject before running: {joined}"
    );

    // With a limit above the real size the join succeeds with 9 rows.
    let joined = s.call(
        "join_sessions",
        json!({
            "left_session_id": left["session_id"],
            "right_session_id": right["session_id"],
            "left_on": ["k"],
            "right_on": ["k"],
            "max_rows": 100
        }),
    );
    assert_eq!(joined["success"], true, "joined={joined}");
    assert_eq!(joined["rows"], 9);
}

#[test]
fn load_data_file_reads_utf16_and_utf8_bom_csv() {
    let dir = tempfile::tempdir().unwrap();

    // UTF-16 LE with BOM, Vietnamese text.
    let text = "name,dept\nAn,Eng\nBình,Phòng Đào Tạo\n";
    let mut utf16 = vec![0xff, 0xfe];
    for unit in text.encode_utf16() {
        utf16.extend_from_slice(&unit.to_le_bytes());
    }
    let utf16_path = dir.path().join("data-utf16.csv");
    std::fs::write(&utf16_path, &utf16).unwrap();

    // UTF-8 with BOM.
    let mut utf8_bom = vec![0xef, 0xbb, 0xbf];
    utf8_bom.extend_from_slice(text.as_bytes());
    let utf8_path = dir.path().join("data-utf8.csv");
    std::fs::write(&utf8_path, &utf8_bom).unwrap();

    let mut s = Server::start_in(Some(dir.path()));

    let le = s.call(
        "load_data_file",
        json!({"file_path": utf16_path.to_string_lossy(), "encoding": "utf-16"}),
    );
    assert_eq!(le["success"], true, "utf-16={le}");
    assert_eq!(le["rows"], 2);
    assert_eq!(le["column_names"], json!(["name", "dept"]));

    let bom = s.call(
        "load_data_file",
        json!({"file_path": utf8_path.to_string_lossy(), "encoding": "utf-8-sig"}),
    );
    assert_eq!(bom["success"], true, "utf-8-sig={bom}");
    assert_eq!(bom["rows"], 2);

    // utf-16 without a BOM is rejected with a stable code.
    let no_bom = dir.path().join("no-bom.csv");
    let mut body = Vec::new();
    for unit in text.encode_utf16() {
        body.extend_from_slice(&unit.to_le_bytes());
    }
    std::fs::write(&no_bom, &body).unwrap();
    let rejected = s.call(
        "load_data_file",
        json!({"file_path": no_bom.to_string_lossy(), "encoding": "utf-16"}),
    );
    assert_eq!(rejected["success"], false, "no_bom={rejected}");
    assert_eq!(rejected["code"], "encoding_bom_required");

    // Encoding is rejected for a non-text format instead of being ignored.
    let jsonl = dir.path().join("data.jsonl");
    std::fs::write(&jsonl, "{\"a\":1}\n").unwrap();
    let refused = s.call(
        "load_data_file",
        json!({"file_path": jsonl.to_string_lossy(), "format": "jsonl", "encoding": "utf-16"}),
    );
    assert_eq!(refused["success"], false, "jsonl={refused}");
    assert_eq!(refused["code"], "unsupported_encoding");
}

#[test]
fn search_tools_paginates_without_gaps_or_duplicates() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Server::start_discovery(dir.path());

    // Page through every CSV tool three at a time.
    let mut seen: Vec<String> = Vec::new();
    let mut offset = 0usize;
    let mut total = None;
    loop {
        let page = s.call(
            "search_tools",
            json!({"query": "csv", "group": "csv", "limit": 3, "offset": offset}),
        );
        let results = page["results"].as_array().unwrap().clone();
        let page_total = page["total_matches"].as_u64().unwrap() as usize;
        total.get_or_insert(page_total);
        for row in &results {
            let name = row["name"].as_str().unwrap().to_string();
            assert!(!seen.contains(&name), "duplicate {name} across pages");
            assert!(
                row["classification"].as_str().is_some(),
                "every result carries a classification: {row}"
            );
            seen.push(name);
        }
        if !page["has_more"].as_bool().unwrap() {
            assert!(results.len() <= 3);
            break;
        }
        offset += results.len();
        assert!(offset < page_total, "has_more must imply more rows");
    }
    assert_eq!(
        Some(seen.len()),
        total,
        "pages must cover total_matches exactly"
    );

    // A Vietnamese group word narrows to that group.
    let vietnamese = s.call("search_tools", json!({"query": "bảng tính", "limit": 5}));
    let groups: Vec<String> = vietnamese["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["group"].as_str().unwrap().to_string())
        .collect();
    assert!(!groups.is_empty(), "bảng tính must match something");
    assert!(
        groups.iter().all(|group| group == "excel"),
        "bảng tính must narrow to excel: {groups:?}"
    );

    // list_tool_groups counts match the catalog.
    let groups = s.call("list_tool_groups", json!({}));
    assert_eq!(groups["success"], true);
    let total_tools = groups["total_tools"].as_u64().unwrap();
    let summed: u64 = groups["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|group| group["count"].as_u64().unwrap())
        .sum();
    assert_eq!(summed, total_tools, "group counts must cover every tool");

    // get_tool_examples returns a curated example and a schema-derived one.
    let curated = s.call("get_tool_examples", json!({"name": "load_csv"}));
    assert_eq!(curated["success"], true);
    assert_eq!(
        curated["examples"][0]["arguments"]["file_path"],
        "/data/report.csv"
    );
    let derived = s.call("get_tool_examples", json!({"name": "filter_rows"}));
    assert_eq!(derived["success"], true);
    assert!(!derived["examples"].as_array().unwrap().is_empty());
}

#[test]
fn structured_yaml_and_toml_tools_work_over_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let yaml_path = dir.path().join("app.yaml");
    std::fs::write(
        &yaml_path,
        "# keep me\nserver:\n  host: localhost\n  ports:\n    - 80\n",
    )
    .unwrap();
    let toml_path = dir.path().join("app.toml");
    std::fs::write(
        &toml_path,
        "# keep me\n[server]\nhost = \"localhost\"\nports = [80]\n",
    )
    .unwrap();
    let mut s = Server::start_in(Some(dir.path()));
    let yaml_arg = yaml_path.to_string_lossy().to_string();
    let toml_arg = toml_path.to_string_lossy().to_string();

    let yaml_read = s.call(
        "read_yaml",
        json!({"file_path": yaml_arg, "path": "server.host"}),
    );
    assert_eq!(yaml_read["success"], true, "read_yaml={yaml_read}");
    assert_eq!(yaml_read["value"], "localhost");
    assert_eq!(yaml_read["type"], "scalar");

    let yaml_patch = s.call(
        "patch_yaml",
        json!({
            "file_path": yaml_arg,
            "operations": [
                {"op": "set", "path": "server.host", "value": "example.com"},
                {"op": "insert", "path": "server.ports", "value": 443}
            ],
            "dry_run": false
        }),
    );
    assert_eq!(yaml_patch["success"], true, "patch_yaml={yaml_patch}");
    assert_eq!(yaml_patch["applied"], true);
    let saved = std::fs::read_to_string(&yaml_path).unwrap();
    assert!(saved.contains("# keep me"), "saved={saved}");
    assert!(saved.contains("example.com"), "saved={saved}");
    assert!(saved.contains("443"), "saved={saved}");

    let toml_read = s.call(
        "read_toml",
        json!({"file_path": toml_arg, "path": "server.ports[0]"}),
    );
    assert_eq!(toml_read["success"], true, "read_toml={toml_read}");
    assert_eq!(toml_read["value"], 80);

    let toml_patch = s.call(
        "patch_toml",
        json!({
            "file_path": toml_arg,
            "operations": [
                {"op": "set", "path": "server.host", "value": "example.com"},
                {"op": "insert", "path": "server.ports", "value": 443}
            ],
            "dry_run": false
        }),
    );
    assert_eq!(toml_patch["success"], true, "patch_toml={toml_patch}");
    assert_eq!(toml_patch["applied"], true);
    let saved = std::fs::read_to_string(&toml_path).unwrap();
    assert!(saved.contains("# keep me"), "saved={saved}");
    assert!(saved.contains("example.com"), "saved={saved}");
    assert!(saved.contains("443"), "saved={saved}");

    // A dry run must not touch the file.
    let before = std::fs::read_to_string(&toml_path).unwrap();
    let dry = s.call(
        "patch_toml",
        json!({
            "file_path": toml_arg,
            "operations": [{"op": "set", "path": "server.host", "value": "other"}]
        }),
    );
    assert_eq!(dry["success"], true, "dry={dry}");
    assert_eq!(dry["applied"], false);
    assert_eq!(std::fs::read_to_string(&toml_path).unwrap(), before);
}

#[test]
fn relational_and_import_tools_work_over_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Server::start_in(Some(dir.path()));

    // Two sessions for compare and join.
    let left = s.call(
        "load_csv_from_content",
        json!({"content": "id,name,score\n1,a,10\n2,b,20\n3,c,30\n"}),
    );
    let left_id = left["session_id"].as_str().unwrap().to_string();
    let right = s.call(
        "load_csv_from_content",
        json!({"content": "id,name,score\n1,a,10\n2,B,25\n4,d,40\n"}),
    );
    let right_id = right["session_id"].as_str().unwrap().to_string();

    // Compare reports added, removed and changed rows.
    let cmp = s.call(
        "compare_csv_sessions",
        json!({"left_session_id": left_id, "right_session_id": right_id, "keys": ["id"]}),
    );
    assert_eq!(cmp["success"], true, "compare={cmp}");
    assert_eq!(cmp["only_left"], 1);
    assert_eq!(cmp["only_right"], 1);
    assert_eq!(cmp["changed"], 1);
    assert_eq!(cmp["unchanged"], 1);

    // Compare can materialize the diff table in a new session.
    let cmp2 = s.call(
        "compare_csv_sessions",
        json!({
            "left_session_id": left_id,
            "right_session_id": right_id,
            "keys": ["id"],
            "create_diff_session": true
        }),
    );
    let diff_id = cmp2["diff_session_id"].as_str().unwrap().to_string();
    let diff_info = s.call("get_session_info", json!({"session_id": diff_id}));
    assert_eq!(diff_info["rows"], 3, "diff={diff_info}");

    // Join creates a new session and leaves the sources untouched.
    let joined = s.call(
        "join_sessions",
        json!({
            "left_session_id": left_id,
            "right_session_id": right_id,
            "how": "inner",
            "left_on": ["id"],
            "right_on": ["id"]
        }),
    );
    assert_eq!(joined["success"], true, "join={joined}");
    assert_eq!(joined["rows"], 2);
    let left_info = s.call("get_session_info", json!({"session_id": left_id}));
    assert_eq!(left_info["rows"], 3);

    // Pivot creates a new wide session.
    let pivot_src = s.call(
        "load_csv_from_content",
        json!({"content": "region,quarter,sales\nnorth,Q1,10\nnorth,Q2,20\nsouth,Q1,30\n"}),
    );
    let pivot_id = pivot_src["session_id"].as_str().unwrap().to_string();
    let pivoted = s.call(
        "pivot_table",
        json!({
            "session_id": pivot_id,
            "index": ["region"],
            "columns": ["quarter"],
            "values": "sales",
            "aggregation": "sum"
        }),
    );
    assert_eq!(pivoted["success"], true, "pivot={pivoted}");
    assert_eq!(pivoted["rows"], 2);
    let columns = pivoted["columns"].as_array().unwrap();
    assert!(
        columns.iter().any(|name| name == "Q1"),
        "columns={columns:?}"
    );
    assert!(
        columns.iter().any(|name| name == "Q2"),
        "columns={columns:?}"
    );

    // load_data_file reads JSON Lines.
    let jsonl = dir.path().join("rows.jsonl");
    std::fs::write(
        &jsonl,
        "{\"id\":1,\"name\":\"a\"}\n{\"id\":2,\"name\":\"b\"}\n",
    )
    .unwrap();
    let loaded_jsonl = s.call(
        "load_data_file",
        json!({"file_path": jsonl.to_string_lossy()}),
    );
    assert_eq!(loaded_jsonl["success"], true, "jsonl={loaded_jsonl}");
    assert_eq!(loaded_jsonl["rows"], 2);

    // load_data_file reads TSV.
    let tsv = dir.path().join("rows.tsv");
    std::fs::write(&tsv, "id\tname\n1\ta\n2\tb\n3\tc\n").unwrap();
    let loaded_tsv = s.call(
        "load_data_file",
        json!({"file_path": tsv.to_string_lossy()}),
    );
    assert_eq!(loaded_tsv["success"], true, "tsv={loaded_tsv}");
    assert_eq!(loaded_tsv["rows"], 3);

    // load_data_file reads Parquet exported from a session.
    let parquet = dir.path().join("rows.parquet");
    let exported = s.call(
        "export_csv",
        json!({
            "session_id": left_id,
            "file_path": parquet.to_string_lossy(),
            "format": "parquet"
        }),
    );
    assert_eq!(exported["success"], true, "export={exported}");
    let loaded_parquet = s.call(
        "load_data_file",
        json!({"file_path": parquet.to_string_lossy()}),
    );
    assert_eq!(loaded_parquet["success"], true, "parquet={loaded_parquet}");
    assert_eq!(loaded_parquet["rows"], 3);

    // Unknown extensions are rejected instead of guessed.
    let bad = s.call("load_data_file", json!({"file_path": "x.unknown"}));
    assert_eq!(bad["code"], "unsupported_format", "bad={bad}");
}

#[test]
fn filesystem_tools_work_over_mcp() {
    let dir = tempfile::tempdir().unwrap();
    // The server's working directory is the temp dir, so the default allowlist
    // (the working directory) covers it.
    let mut s = Server::start_in(Some(dir.path()));
    let root = dir.path().to_string_lossy().to_string();

    // write_file creates a new file and reports the byte count.
    let note = dir.path().join("note.txt");
    let note_arg = note.to_string_lossy().to_string();
    let written = s.call(
        "write_file",
        json!({"path": note_arg, "content": "Xin chào\n"}),
    );
    assert_eq!(written["success"], true, "write={written}");
    assert_eq!(written["bytes"], 10);

    // A second write without overwrite is refused.
    let refused = s.call("write_file", json!({"path": note_arg, "content": "again"}));
    assert_eq!(refused["code"], "already_exists", "refused={refused}");
    let overwritten = s.call(
        "write_file",
        json!({"path": note_arg, "content": "again", "overwrite": true}),
    );
    assert_eq!(overwritten["success"], true, "overwrite={overwritten}");

    // read_file returns the content.
    let read = s.call("read_file", json!({"path": note_arg}));
    assert_eq!(read["success"], true, "read={read}");
    assert_eq!(read["content"], "again");

    // get_file_info reports metadata without content.
    let info = s.call("get_file_info", json!({"path": note_arg}));
    assert_eq!(info["success"], true, "info={info}");
    assert_eq!(info["info"]["kind"], "file");
    assert_eq!(info["info"]["size_bytes"], 5);

    // create_directory creates a nested tree.
    let nested = dir.path().join("a").join("b");
    let created = s.call(
        "create_directory",
        json!({"path": nested.to_string_lossy()}),
    );
    assert_eq!(created["success"], true, "create={created}");
    assert_eq!(created["created"], true);

    // copy_file then move_file (rename) inside the same directory.
    let copy = dir.path().join("copy.txt");
    let copied = s.call(
        "copy_file",
        json!({"source_path": note_arg, "destination_path": copy.to_string_lossy()}),
    );
    assert_eq!(copied["success"], true, "copy={copied}");
    assert_eq!(copied["bytes"], 5);
    let renamed = dir.path().join("renamed.txt");
    let moved = s.call(
        "move_file",
        json!({"source_path": copy.to_string_lossy(), "destination_path": renamed.to_string_lossy()}),
    );
    assert_eq!(moved["success"], true, "move={moved}");
    assert!(!copy.exists());
    assert!(renamed.exists());

    // list_files and search_files see the entries.
    let listed = s.call("list_files", json!({"path": root}));
    assert_eq!(listed["success"], true, "list={listed}");
    let names: Vec<String> = listed["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["name"].as_str().unwrap().to_string())
        .collect();
    assert!(names.contains(&"note.txt".to_string()), "names={names:?}");
    assert!(
        names.contains(&"renamed.txt".to_string()),
        "names={names:?}"
    );
    let found = s.call("search_files", json!({"path": root, "query": "renamed"}));
    assert_eq!(found["success"], true, "search={found}");
    assert_eq!(found["entries"].as_array().unwrap().len(), 1);

    // delete_file requires confirm and refuses directories.
    let unconfirmed = s.call("delete_file", json!({"path": renamed.to_string_lossy()}));
    assert_eq!(unconfirmed["code"], "confirmation_required");
    let directory_delete = s.call(
        "delete_file",
        json!({"path": nested.to_string_lossy(), "confirm": true}),
    );
    assert_eq!(directory_delete["code"], "not_a_file");
    let deleted = s.call(
        "delete_file",
        json!({"path": renamed.to_string_lossy(), "confirm": true}),
    );
    assert_eq!(deleted["success"], true, "delete={deleted}");
    assert!(!renamed.exists());

    // Paths outside the allowlist are rejected.
    let outside = tempfile::tempdir().unwrap();
    let outside_file = outside.path().join("secret.txt");
    std::fs::write(&outside_file, "no").unwrap();
    let denied = s.call("read_file", json!({"path": outside_file.to_string_lossy()}));
    assert_eq!(denied["code"], "path_not_allowed", "denied={denied}");
}

/// Build a minimal one-page PDF with the given text in its content stream.
fn minimal_pdf(text: &str) -> Vec<u8> {
    let content = format!("BT /F1 24 Tf 72 720 Td ({text}) Tj ET");
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_string(),
        format!(
            "<< /Length {} >>\nstream\n{}\nendstream",
            content.len(),
            content
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (index, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.push_str(&format!("{} 0 obj\n{}\nendobj\n", index + 1, body));
    }
    let xref = out.len();
    out.push_str(&format!("xref\n0 {}\n", objects.len() + 1));
    out.push_str("0000000000 65535 f \n");
    for offset in &offsets {
        out.push_str(&format!("{offset:010} 00000 n \n"));
    }
    out.push_str(&format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
        objects.len() + 1,
        xref
    ));
    out.into_bytes()
}

#[test]
fn pdf_tools_work_over_mcp() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Server::start_in(Some(dir.path()));
    let pdf = dir.path().join("sample.pdf");
    std::fs::write(&pdf, minimal_pdf("Hello PDF world")).unwrap();
    let pdf_arg = pdf.to_string_lossy().to_string();

    // pdf_info reports the page count and version.
    let info = s.call("pdf_info", json!({"path": pdf_arg}));
    assert_eq!(info["success"], true, "info={info}");
    assert_eq!(info["info"]["pages"], 1);
    assert_eq!(info["info"]["encrypted"], false);
    assert_eq!(info["info"]["version"], "1.4");

    // extract_pdf_text returns the page text.
    let extracted = s.call("extract_pdf_text", json!({"path": pdf_arg}));
    assert_eq!(extracted["success"], true, "extract={extracted}");
    assert_eq!(extracted["pages"].as_array().unwrap().len(), 1);
    assert!(extracted["pages"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Hello PDF world"));
    assert_eq!(extracted["truncated"], false);

    // A small character limit reports truncated.
    let limited = s.call("extract_pdf_text", json!({"path": pdf_arg, "max_chars": 3}));
    assert_eq!(limited["truncated"], true, "limited={limited}");
    assert_eq!(limited["total_chars"], 3);

    // An out-of-range page is rejected.
    let bad_page = s.call("extract_pdf_text", json!({"path": pdf_arg, "pages": [5]}));
    assert_eq!(bad_page["code"], "invalid_page", "bad_page={bad_page}");

    // search_pdf_text finds the query and returns a snippet.
    let found = s.call("search_pdf_text", json!({"path": pdf_arg, "query": "pdf"}));
    assert_eq!(found["success"], true, "found={found}");
    assert_eq!(found["total_matches"], 1);
    assert_eq!(found["matches"][0]["page"], 1);
    assert!(found["matches"][0]["snippet"]
        .as_str()
        .unwrap()
        .to_lowercase()
        .contains("pdf"));

    // A non-PDF file is rejected with a stable code.
    let not_pdf = dir.path().join("note.txt");
    std::fs::write(&not_pdf, "not a pdf").unwrap();
    let invalid = s.call("pdf_info", json!({"path": not_pdf.to_string_lossy()}));
    assert_eq!(invalid["code"], "invalid_pdf", "invalid={invalid}");
}
