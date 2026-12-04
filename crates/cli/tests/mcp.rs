//! End-to-end tests for `pigeoncoop mcp` (FOUND-902): the MCP stdio server runs
//! as a real subprocess with piped stdio. Checks protocol-clean stdout, version
//! negotiation, CLI/MCP projection parity, reconnect behavior and control
//! request phases.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{json, Value};

const BIN: &str = env!("CARGO_BIN_EXE_pigeoncoop");
const WORKFLOW: &str = "1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d";
const RUN: &str = "5b0e6a7c-1d2e-4f30-8a41-b2c3d4e5f607";
const REQUEST: &str = "6c1f7b8d-2e3f-4a41-9b52-c3d4e5f60718";
const PROTOCOL: &str = "2025-11-25";

struct Project {
    dir: PathBuf,
}

impl Project {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("pigeoncoop-mcp-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        Self { dir }
    }

    fn db(&self) -> String {
        self.dir.join("rec.db").display().to_string()
    }

    /// One CLI invocation; returns the full output envelope.
    fn cli(&self, args: &[&str], stdin: &str) -> Value {
        let mut child = Command::new(BIN)
            .args(args)
            .arg(format!("--db={}", self.db()))
            .current_dir(&self.dir)
            .env_remove("PIGEONCOOP_DB")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn server(&self) -> Server {
        Server::start(&self.dir, &self.db())
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

struct Server {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

impl Server {
    fn start(dir: &PathBuf, db: &str) -> Self {
        let mut child = Command::new(BIN)
            .args(["--db", db, "mcp"])
            .current_dir(dir)
            .env_remove("PIGEONCOOP_DB")
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self { child, stdin, stdout, next_id: 1 }
    }

    fn send_raw(&mut self, line: &str) {
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{line}").unwrap();
        stdin.flush().unwrap();
    }

    fn read(&mut self) -> Value {
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        assert!(line.ends_with('\n'), "message must end with a newline: {line:?}");
        let msg: Value = serde_json::from_str(line.trim_end()).expect("stdout carries only JSON-RPC messages");
        assert_eq!(msg["jsonrpc"], "2.0");
        msg
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send_raw(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string());
        let msg = self.read();
        assert_eq!(msg["id"], id);
        msg
    }

    fn initialize(&mut self) -> Value {
        let r = self.request(
            "initialize",
            json!({"protocolVersion": PROTOCOL, "capabilities": {}, "clientInfo": {"name": "test", "version": "0"}}),
        );
        self.send_raw(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
        r
    }

    /// Call a tool; returns (isError, structuredContent envelope).
    fn tool(&mut self, name: &str, arguments: Value) -> (bool, Value) {
        let r = self.request("tools/call", json!({"name": name, "arguments": arguments}));
        let result = &r["result"];
        let text: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(text, result["structuredContent"], "text and structured content agree");
        (result["isError"].as_bool().unwrap(), result["structuredContent"].clone())
    }

    fn ok(&mut self, name: &str, arguments: Value) -> Value {
        let (is_error, envelope) = self.tool(name, arguments);
        assert!(!is_error, "{name} failed: {envelope}");
        assert_eq!(envelope["ok"], true);
        envelope["data"].clone()
    }

    /// Close stdin (connection loss) and collect the remaining output.
    fn close(mut self) -> (i32, String, String) {
        drop(self.stdin.take());
        let mut rest = String::new();
        std::io::Read::read_to_string(&mut self.stdout, &mut rest).unwrap();
        let mut stderr = String::new();
        std::io::Read::read_to_string(self.child.stderr.as_mut().unwrap(), &mut stderr).unwrap();
        let status = self.child.wait().unwrap();
        (status.code().unwrap(), rest, stderr)
    }
}

fn report(id: &str, session: &str, payload: Value) -> Value {
    json!({
        "schema_version": 1, "report_id": id, "source": "assistant_report", "mode": "real",
        "owner": {"harness": "claude_code", "session_id": session},
        "run_id": RUN, "workflow_id": WORKFLOW, "workflow_revision": 3,
        "produced_at": "2026-12-04T21:00:00Z",
        "body": {"kind": "activity", "event_type": "task.started", "payload": payload}
    })
}

/// Drop wall-clock fields (`*_at`) so projections from separate processes compare.
fn normalize(v: &Value) -> Value {
    match v {
        Value::Object(m) => {
            Value::Object(m.iter().filter(|(k, _)| !k.ends_with("_at")).map(|(k, v)| (k.clone(), normalize(v))).collect())
        }
        Value::Array(a) => Value::Array(a.iter().map(normalize).collect()),
        other => other.clone(),
    }
}

#[test]
fn stdio_is_protocol_clean_and_version_is_negotiated() {
    let p = Project::new("clean");
    let mut s = p.server();
    // Requests before initialize are refused; ping is always allowed.
    assert_eq!(s.request("tools/list", json!({}))["error"]["code"], -32600);
    let init = s.initialize();
    assert_eq!(init["result"]["protocolVersion"], PROTOCOL);
    assert_eq!(init["result"]["serverInfo"]["name"], "pigeoncoop");
    assert_eq!(init["result"]["capabilities"]["tools"]["listChanged"], false);

    let tools = s.request("tools/list", json!({}));
    let names: Vec<&str> = tools["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"run_open") && names.contains(&"control_request") && names.contains(&"control_report"));
    assert!(!names.iter().any(|n| n.contains("start") || n.contains("hook")), "no orchestration tools: {names:?}");

    // Tool failures are tool execution errors carrying the CLI error envelope.
    let (is_error, env) = s.tool("run_inspect", json!({"run_id": "not-a-uuid"}));
    assert!(is_error);
    assert_eq!(env["error"]["code"], "invalid_input");
    let (is_error, env) = s.tool("run_open", json!({"workflow_id": WORKFLOW}));
    assert!(is_error);
    assert_eq!(env["error"]["code"], "usage");
    assert_eq!(s.request("tools/call", json!({"name": "start_run"}))["error"]["code"], -32602);
    s.send_raw("{broken");
    assert_eq!(s.read()["error"]["code"], -32700);
    assert_eq!(s.request("ping", json!({}))["result"], json!({}));

    let (code, rest, stderr) = s.close();
    assert_eq!(code, 0);
    assert!(rest.is_empty(), "no output after input closes: {rest}");
    assert!(stderr.contains("pigeoncoop mcp: protocol 2025-11-25"));
    assert!(stderr.contains("pigeoncoop: database"), "diagnostics go to stderr: {stderr}");

    // An unsupported client version is answered with the pinned version.
    let mut s = p.server();
    let r = s.request("initialize", json!({"protocolVersion": "2024-11-05", "capabilities": {}, "clientInfo": {"name": "old", "version": "0"}}));
    assert_eq!(r["result"]["protocolVersion"], PROTOCOL);
    let (_, _, stderr) = s.close();
    assert!(stderr.contains("unsupported protocol 2024-11-05"));
}

#[test]
fn cli_and_mcp_fixtures_produce_identical_projections() {
    let open = ["run", "open", "--run-id", RUN, "--workflow-id", WORKFLOW, "--workflow-revision", "3", "--harness", "claude_code", "--session-id", "sess-a"];
    let r1 = report("r-1", "sess-a", json!({"task": "FOUND-902", "note": "token sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789"}));
    let r2 = report("r-2", "sess-a", json!({"task": "FOUND-902", "step": 2}));

    let cli = Project::new("parity-cli");
    cli.cli(&open, "");
    cli.cli(&["report", "append", "-"], &json!([r1, r2]).to_string());
    cli.cli(&["control", "request", RUN, "--action", "approve", "--actor", "alice", "--request-id", REQUEST], "");

    let mcp = Project::new("parity-mcp");
    let mut s = mcp.server();
    s.initialize();
    s.ok("run_open", json!({"run_id": RUN, "workflow_id": WORKFLOW, "workflow_revision": 3, "harness": "claude_code", "session_id": "sess-a"}));
    s.ok("report_append", json!({"report": [r1, r2]}));
    let created = s.ok("control_request", json!({"run_id": RUN, "action": "approve", "actor": "alice", "request_id": REQUEST}));
    assert_eq!(created["state"], "requested");
    assert_eq!(created["request"]["origin"], "mcp");

    let mcp_history = s.ok("run_history", json!({"run_id": RUN}));
    let mcp_inspect = s.ok("run_inspect", json!({"run_id": RUN}));
    let mcp_export = s.ok("run_export", json!({"run_id": RUN}));
    let mcp_gaps = s.ok("run_gaps", json!({"run_id": RUN}));
    s.close();

    let data = |v: Value| v["data"].clone();
    let cli_history = data(cli.cli(&["run", "history", RUN], ""));
    let cli_inspect = data(cli.cli(&["run", "inspect", RUN], ""));
    let cli_export = data(cli.cli(&["run", "export", RUN], ""));
    let cli_gaps = data(cli.cli(&["run", "gaps", RUN], ""));

    assert_eq!(normalize(&mcp_history), normalize(&cli_history));
    assert_eq!(normalize(&mcp_export), normalize(&cli_export));
    assert_eq!(normalize(&mcp_gaps), normalize(&cli_gaps));
    assert!(!mcp_gaps["gaps"].as_array().unwrap().is_empty(), "redaction applies on the MCP path");
    // Only the request origin differs (cli vs mcp); the recorded projection is the same.
    let mut cli_inspect = normalize(&cli_inspect);
    assert_eq!(cli_inspect["inspection"]["pending_requests"][0]["request"]["origin"], "cli");
    cli_inspect["inspection"]["pending_requests"][0]["request"]["origin"] = json!("mcp");
    assert_eq!(normalize(&mcp_inspect), cli_inspect);
}

#[test]
fn reconnect_neither_adopts_ownership_nor_duplicates_reports() {
    let p = Project::new("reconnect");
    let r1 = report("r-1", "sess-a", json!({"n": 1}));

    let mut s = p.server();
    s.initialize();
    s.ok("run_open", json!({"run_id": RUN, "workflow_id": WORKFLOW, "workflow_revision": 3, "harness": "claude_code", "session_id": "sess-a"}));
    let first = s.ok("report_append", json!({"report": r1}));
    assert_eq!(first["acks"][0]["ack"], json!({"outcome": "appended", "sequence": 2}));
    let cursor = s.ok("run_history", json!({"run_id": RUN}))["next_cursor"].clone();
    s.close(); // connection lost mid-session

    // A new connection (possibly another MCP host session) resends the report.
    let mut s = p.server();
    s.initialize();
    let again = s.ok("report_append", json!({"report": r1}));
    assert_eq!(again["acks"][0]["ack"], json!({"outcome": "duplicate", "sequence": 2}));
    let page = s.ok("run_history", json!({"run_id": RUN, "cursor": cursor}));
    assert!(page["records"].as_array().unwrap().is_empty(), "no duplicate records after reconnect");

    // Reconnecting grants no ownership: another session cannot open or report on the run.
    let (is_error, env) =
        s.tool("run_open", json!({"run_id": RUN, "workflow_id": WORKFLOW, "workflow_revision": 3, "harness": "claude_code", "session_id": "mcp-host-2"}));
    assert!(is_error);
    assert_eq!(env["error"]["code"], "conflict");
    let (is_error, env) = s.tool("report_append", json!({"report": report("r-x", "mcp-host-2", json!({}))}));
    assert!(is_error);
    assert_eq!(env["error"]["code"], "conflict");

    let runs = s.ok("run_list", json!({}));
    assert_eq!(runs["runs"].as_array().unwrap().len(), 1);
    assert_eq!(runs["runs"][0]["owner"]["session_id"], "sess-a");
    assert_eq!(s.ok("run_inspect", json!({"run_id": RUN}))["inspection"]["report_count"], 2);
    let (code, _, _) = s.close();
    assert_eq!(code, 0);
}

#[test]
fn control_phases_stay_distinct_and_nothing_is_auto_approved() {
    let p = Project::new("control");
    let mut s = p.server();
    s.initialize();
    s.ok("run_open", json!({"run_id": RUN, "workflow_id": WORKFLOW, "workflow_revision": 3, "harness": "claude_code", "session_id": "sess-a"}));

    let created = s.ok("control_request", json!({"run_id": RUN, "action": "approve", "actor": "alice", "request_id": REQUEST}));
    assert_eq!(created["state"], "requested");
    // A request appends no report and is neither delivered nor acknowledged.
    let inspect = s.ok("run_inspect", json!({"run_id": RUN}));
    assert_eq!(inspect["inspection"]["report_count"], 1);
    assert_eq!(inspect["inspection"]["pending_requests"][0]["last_phase"], Value::Null);

    // Delivery belongs to hooks; acknowledgment/outcome only to the owner session.
    let (is_error, env) = s.tool("control_report", json!({"request_id": REQUEST, "session_id": "sess-a", "phase": "delivered"}));
    assert!(is_error);
    assert_eq!(env["error"]["code"], "usage", "delivered is not an MCP-reportable phase: {env}");
    let (is_error, env) = s.tool("control_report", json!({"request_id": REQUEST, "session_id": "mcp-host", "phase": "acknowledged"}));
    assert!(is_error);
    assert_eq!(env["error"]["code"], "conflict");

    s.ok("control_report", json!({"request_id": REQUEST, "session_id": "sess-a", "phase": "acknowledged"}));
    let pending = s.ok("control_pending", json!({"run_id": RUN}));
    assert_eq!(pending["pending_requests"][0]["last_phase"], "acknowledged");
    let (is_error, env) = s.tool("control_report", json!({"request_id": REQUEST, "session_id": "sess-a", "phase": "outcome_observed"}));
    assert!(is_error);
    assert_eq!(env["error"]["code"], "invalid_input");
    s.ok("control_report", json!({"request_id": REQUEST, "session_id": "sess-a", "phase": "outcome_observed", "outcome": "applied"}));
    assert!(s.ok("control_pending", json!({"session_id": "sess-a"}))["pending_requests"].as_array().unwrap().is_empty());
    s.close();
}
