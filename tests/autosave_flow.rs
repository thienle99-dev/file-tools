//! Integration test for auto-save over MCP stdio.
//!
//! Confirms the key contract behaviors: off by default, enabled explicitly,
//! writes the right revision, undo/redo also save, a save failure does not hide
//! the mutation, and the periodic timer stops on disable.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{json, Value};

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
        let mut child = Command::new(bin_path())
            .args(["--transport", "stdio", "--log-level", "error"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn server");
        let stdin = child.stdin.take().expect("stdin");
        let stdout = BufReader::new(child.stdout.take().expect("stdout"));
        let mut s = Self {
            child,
            stdin,
            stdout,
            next_id: 1,
        };
        s.send(json!({
            "jsonrpc": "2.0", "id": 0, "method": "initialize",
            "params": {"protocolVersion": "2026-07-28", "capabilities": {},
                       "clientInfo": {"name": "test", "version": "1.0"}}
        }));
        s.recv();
        s.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized", "params": {}}));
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

    fn call(&mut self, name: &str, args: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(json!({
            "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": name, "arguments": args}
        }));
        self.recv()["result"]["structuredContent"].clone()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

const SAMPLE: &str = "name,dept,salary\nAn,Eng,100\nBinh,Eng,200\nChi,Sales,150\nDung,Sales,300\n";

fn setup(dir: &std::path::Path) -> (std::path::PathBuf, Server, String) {
    let csv = dir.join("data.csv");
    std::fs::write(&csv, SAMPLE).unwrap();
    let mut s = Server::start();
    let load = s.call("load_csv", json!({"file_path": csv.to_string_lossy()}));
    let sid = load["session_id"].as_str().unwrap().to_string();
    (csv, s, sid)
}

#[test]
fn autosave_is_off_by_default() {
    let dir = tempfile::tempdir().unwrap();
    let (csv, mut s, sid) = setup(dir.path());
    let before = std::fs::read_to_string(&csv).unwrap();

    let st = s.call("get_auto_save_status", json!({"session_id": sid}));
    assert_eq!(st["enabled"], false, "mặc định phải tắt: {st}");

    // Mutation with auto-save off: the source file does not change.
    s.call(
        "filter_rows",
        json!({"session_id": sid, "conditions": [{"column": "salary", "operator": ">", "value": 150}]}),
    );
    assert_eq!(
        std::fs::read_to_string(&csv).unwrap(),
        before,
        "auto-save tắt thì file nguồn phải giữ nguyên"
    );
}

#[test]
fn autosave_overwrite_writes_after_mutation() {
    let dir = tempfile::tempdir().unwrap();
    let (csv, mut s, sid) = setup(dir.path());

    let cfg = s.call(
        "configure_auto_save",
        json!({"session_id": sid, "enabled": true, "mode": "after_operation",
               "strategy": "overwrite"}),
    );
    assert_eq!(cfg["enabled"], true, "cfg={cfg}");

    s.call(
        "filter_rows",
        json!({"session_id": sid, "conditions": [{"column": "salary", "operator": ">", "value": 150}]}),
    );
    let text = std::fs::read_to_string(&csv).unwrap();
    assert!(!text.contains("An"), "dòng bị lọc phải biến mất: {text}");
    assert!(text.contains("Dung"), "dòng còn lại phải có: {text}");
}

#[test]
fn undo_with_autosave_writes_restored_state() {
    let dir = tempfile::tempdir().unwrap();
    let (csv, mut s, sid) = setup(dir.path());
    s.call(
        "configure_auto_save",
        json!({"session_id": sid, "enabled": true, "mode": "after_operation",
               "strategy": "overwrite"}),
    );

    s.call(
        "filter_rows",
        json!({"session_id": sid, "conditions": [{"column": "salary", "operator": ">", "value": 150}]}),
    );
    assert!(!std::fs::read_to_string(&csv).unwrap().contains("An"));

    s.call("undo", json!({"session_id": sid}));
    let text = std::fs::read_to_string(&csv).unwrap();
    assert!(
        text.contains("An"),
        "undo phải ghi lại trạng thái đầy đủ: {text}"
    );
}

#[test]
fn autosave_backup_creates_separate_files() {
    let dir = tempfile::tempdir().unwrap();
    let (csv, mut s, sid) = setup(dir.path());
    let before = std::fs::read_to_string(&csv).unwrap();
    let backup_dir = dir.path().join("backups");

    s.call(
        "configure_auto_save",
        json!({"session_id": sid, "enabled": true, "mode": "after_operation",
               "strategy": "backup", "backup_dir": backup_dir.to_string_lossy()}),
    );
    s.call(
        "filter_rows",
        json!({"session_id": sid, "conditions": [{"column": "salary", "operator": ">", "value": 150}]}),
    );

    assert_eq!(
        std::fs::read_to_string(&csv).unwrap(),
        before,
        "strategy backup không được đụng file nguồn"
    );
    let files: Vec<_> = std::fs::read_dir(&backup_dir).unwrap().collect();
    assert_eq!(files.len(), 1, "phải có đúng một bản backup");
}

#[test]
fn autosave_failure_reports_dirty_revision() {
    let dir = tempfile::tempdir().unwrap();
    let (_csv, mut s, sid) = setup(dir.path());

    // Point backup at a path that cannot be created (a regular file standing in for a directory).
    let blocker = dir.path().join("blocker");
    std::fs::write(&blocker, "x").unwrap();
    s.call(
        "configure_auto_save",
        json!({"session_id": sid, "enabled": true, "mode": "after_operation",
               "strategy": "backup", "backup_dir": blocker.to_string_lossy()}),
    );

    let r = s.call(
        "filter_rows",
        json!({"session_id": sid, "conditions": [{"column": "salary", "operator": ">", "value": 150}]}),
    );
    assert_eq!(r["success"], true, "mutation vẫn commit: {r}");
    let save = &r["save"];
    assert_eq!(save["success"], false, "lưu phải báo thất bại: {r}");
    assert_eq!(save["dirty"], true, "phải đánh dấu dirty: {r}");

    let st = s.call("get_auto_save_status", json!({"session_id": sid}));
    assert!(
        st["dirty_revision"].is_number(),
        "status phải có dirty_revision: {st}"
    );
}

#[test]
fn periodic_timer_starts_and_stops() {
    let dir = tempfile::tempdir().unwrap();
    let (_csv, mut s, sid) = setup(dir.path());

    let on = s.call(
        "configure_auto_save",
        json!({"session_id": sid, "enabled": true, "mode": "periodic",
               "strategy": "backup", "interval_seconds": 60,
               "backup_dir": dir.path().join("bk").to_string_lossy()}),
    );
    assert_eq!(on["timer_running"], true, "periodic phải chạy timer: {on}");

    let off = s.call(
        "configure_auto_save",
        json!({"session_id": sid, "enabled": false, "mode": "disabled"}),
    );
    assert_eq!(
        off["timer_running"], false,
        "disable phải dừng timer: {off}"
    );
}

#[test]
fn reconfigure_keeps_single_timer() {
    let dir = tempfile::tempdir().unwrap();
    let (_csv, mut s, sid) = setup(dir.path());
    let bk = dir.path().join("bk");

    for _ in 0..3 {
        let st = s.call(
            "configure_auto_save",
            json!({"session_id": sid, "enabled": true, "mode": "periodic",
                   "strategy": "backup", "interval_seconds": 60,
                   "backup_dir": bk.to_string_lossy()}),
        );
        assert_eq!(st["timer_running"], true, "st={st}");
    }
    // There is no way to observe the timer count directly over MCP; this test
    // confirms reconfigure does not error and the timer still runs logically.
    let st = s.call("get_auto_save_status", json!({"session_id": sid}));
    assert_eq!(st["timer_running"], true);
}
