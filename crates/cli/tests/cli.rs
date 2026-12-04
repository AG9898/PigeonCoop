//! End-to-end tests for the `pigeoncoop` binary (FOUND-901).
//!
//! Every invocation runs the real binary with stdin/stdout/stderr redirected to
//! pipes (no TTY, no display), parses stdout as the single JSON document and
//! checks that diagnostics stay on stderr.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::{json, Value};

const BIN: &str = env!("CARGO_BIN_EXE_pigeoncoop");
const WORKFLOW: &str = "1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d";

struct Out {
    code: i32,
    json: Value,
    stderr: String,
}

struct Project {
    dir: PathBuf,
}

impl Project {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("pigeoncoop-cli-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        Self { dir }
    }

    fn db(&self) -> String {
        self.dir.join("rec.db").display().to_string()
    }

    fn run(&self, args: &[&str], stdin: &str) -> Out {
        let mut child = Command::new(BIN)
            .args(args)
            .current_dir(&self.dir)
            .env("PIGEONCOOP_DB", self.db())
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        let stdout = String::from_utf8(out.stdout).unwrap();
        assert_eq!(stdout.lines().count(), 1, "stdout must be exactly one JSON line: {stdout}");
        let json: Value = serde_json::from_str(&stdout).expect("stdout is JSON");
        assert_eq!(json["cli_output_version"], 1);
        Out { code: out.status.code().unwrap(), json, stderr: String::from_utf8(out.stderr).unwrap() }
    }

    fn ok(&self, args: &[&str], stdin: &str) -> Value {
        let out = self.run(args, stdin);
        assert_eq!(out.code, 0, "{args:?} failed: {} / {}", out.json, out.stderr);
        assert_eq!(out.json["ok"], true);
        out.json["data"].clone()
    }

    fn open(&self, session: &str) -> String {
        let data = self.ok(
            &["run", "open", "--workflow-id", WORKFLOW, "--workflow-revision", "3", "--harness", "claude_code", "--session-id", session],
            "",
        );
        data["run_id"].as_str().unwrap().to_owned()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn workflow_json(valid: bool) -> String {
    let start = "00000000-0000-4000-8000-000000000001";
    let end = "00000000-0000-4000-8000-000000000002";
    let node = |id: &str, kind: &str| {
        json!({
            "node_id": id, "node_type": kind, "label": kind, "config": {},
            "input_contract": {}, "output_contract": {}, "memory_access": {},
            "retry_policy": {"max_retries": 0, "max_runtime_ms": 1000},
            "display": {"x": 0.0, "y": 0.0}
        })
    };
    let nodes = if valid { vec![node(start, "start"), node(end, "end")] } else { vec![node(end, "end")] };
    let edges = if valid {
        json!([{"edge_id": "00000000-0000-4000-8000-000000000003", "source_node_id": start, "target_node_id": end, "condition_kind": "always"}])
    } else {
        json!([])
    };
    json!({
        "workflow_id": WORKFLOW, "name": "t", "schema_version": 1, "version": 1,
        "metadata": {}, "nodes": nodes, "edges": edges, "default_constraints": {},
        "created_at": "2026-12-04T00:00:00Z", "updated_at": "2026-12-04T00:00:00Z"
    })
    .to_string()
}

#[test]
fn workflow_validate_reports_errors_with_nonzero_exit() {
    let p = Project::new("validate");
    let data = p.ok(&["workflow", "validate", "-"], &workflow_json(true));
    assert_eq!(data["is_valid"], true);

    let out = p.run(&["workflow", "validate", "-"], &workflow_json(false));
    assert_eq!(out.code, 3);
    assert_eq!(out.json["ok"], false);
    assert_eq!(out.json["error"]["code"], "workflow_invalid");
    assert_eq!(out.json["error"]["details"]["errors"][0]["kind"], "no_start_node");
    assert!(out.stderr.contains("workflow_invalid"));
}

#[test]
fn usage_and_input_errors_are_machine_readable() {
    let p = Project::new("errors");
    let out = p.run(&["frobnicate"], "");
    assert_eq!((out.code, out.json["error"]["code"].as_str()), (2, Some("usage")));
    assert!(out.stderr.contains("usage: pigeoncoop"));

    let out = p.run(&["report", "append", "-"], "{not json");
    assert_eq!((out.code, out.json["error"]["code"].as_str()), (3, Some("invalid_input")));

    let out = p.run(&["run", "inspect", "not-a-uuid"], "");
    assert_eq!(out.code, 3);
    // Diagnostics never leak into stdout.
    assert!(!out.json.to_string().contains("pigeoncoop: database"));
    assert!(out.stderr.contains("pigeoncoop: database"));
}

#[test]
fn run_open_pins_one_owner() {
    let p = Project::new("owner");
    let run = p.open("sess-a");
    let again = p.ok(
        &["run", "open", "--run-id", &run, "--workflow-id", WORKFLOW, "--workflow-revision", "3", "--harness", "claude_code", "--session-id", "sess-a"],
        "",
    );
    assert_eq!(again["created"], false);

    let out = p.run(
        &["run", "open", "--run-id", &run, "--workflow-id", WORKFLOW, "--workflow-revision", "3", "--harness", "claude_code", "--session-id", "sess-b"],
        "",
    );
    assert_eq!((out.code, out.json["error"]["code"].as_str()), (4, Some("conflict")));

    let runs = p.ok(&["run", "list"], "");
    assert_eq!(runs["runs"].as_array().unwrap().len(), 1);
    assert_eq!(runs["runs"][0]["owner"]["session_id"], "sess-a");
}

#[test]
fn report_append_is_idempotent_and_rejects_conflicts() {
    let p = Project::new("append");
    let run = p.open("sess-a");
    let report = json!({
        "schema_version": 1, "report_id": "r-1", "source": "assistant_report", "mode": "real",
        "owner": {"harness": "claude_code", "session_id": "sess-a"},
        "run_id": run, "workflow_id": WORKFLOW, "workflow_revision": 3,
        "produced_at": "2026-12-04T21:00:00Z",
        "body": {"kind": "activity", "event_type": "task.started", "payload": {"task": "FOUND-901"}}
    });
    let data = p.ok(&["report", "append", "-"], &report.to_string());
    assert_eq!(data["acks"][0]["ack"], json!({"outcome": "appended", "sequence": 2}));
    let data = p.ok(&["report", "append", "-"], &report.to_string());
    assert_eq!(data["acks"][0]["ack"], json!({"outcome": "duplicate", "sequence": 2}));

    let mut changed = report.clone();
    changed["body"]["payload"]["task"] = json!("other");
    let mut second = report.clone();
    second["report_id"] = json!("r-2");
    let out = p.run(&["report", "append", "-"], &json!([second, changed]).to_string());
    assert_eq!((out.code, out.json["error"]["code"].as_str()), (4, Some("conflict")));
    assert_eq!(out.json["error"]["details"]["failed_index"], 1);
    assert_eq!(out.json["error"]["details"]["accepted"][0]["report_id"], "r-2");
}

#[test]
fn history_cursor_backfills_then_follows() {
    let p = Project::new("history");
    let run = p.open("sess-a");
    for i in 0..4 {
        p.ok(&["hook", "--harness", "claude_code"], &json!({"session_id": "sess-a", "hook_event_name": "PostToolUse", "n": i}).to_string());
    }
    let mut cursor = "0:0".to_owned();
    let mut seen = Vec::new();
    loop {
        let page = p.ok(&["run", "history", &run, "--cursor", &cursor, "--limit", "2"], "");
        let records = page["records"].as_array().unwrap();
        for r in records {
            seen.push(r["position"]["sequence"].as_u64().unwrap());
        }
        cursor = page["next_cursor"].as_str().unwrap().to_owned();
        if page["may_have_more"] == false {
            break;
        }
    }
    assert_eq!(seen, vec![1, 2, 3, 4, 5]);
    assert_eq!(cursor, "0:5");

    // Reconnect: same cursor yields nothing new until a new record arrives.
    let page = p.ok(&["run", "history", &run, "--cursor", &cursor], "");
    assert!(page["records"].as_array().unwrap().is_empty());
    assert_eq!(page["next_cursor"], "0:5");
    p.ok(&["hook", "--harness", "claude_code"], r#"{"session_id":"sess-a","hook_event_name":"Stop"}"#);
    let page = p.ok(&["run", "history", &run, "--cursor", &cursor], "");
    assert_eq!(page["records"][0]["position"]["sequence"], 6);
    assert_eq!(page["records"][0]["provenance"]["source"], "hook");
}

#[test]
fn hook_without_open_run_records_nothing() {
    let p = Project::new("nohook");
    let data = p.ok(&["hook", "--harness", "codex"], r#"{"session_id":"stranger","hook_event_name":"Stop"}"#);
    assert_eq!(data["recorded"], false);
    assert_eq!(data["reason"], "no_open_run");
    assert!(p.ok(&["run", "list"], "")["runs"].as_array().unwrap().is_empty());
}

#[test]
fn control_request_lifecycle_never_claims_execution() {
    let p = Project::new("control");
    let run = p.open("sess-a");
    let created = p.ok(&["control", "request", &run, "--action", "cancel", "--actor", "alice", "--reason", "stop"], "");
    assert_eq!(created["state"], "requested");
    assert_eq!(created["request"]["origin"], "cli");
    assert_eq!(created["request"]["owner_session_id"], "sess-a");
    let request_id = created["request"]["request_id"].as_str().unwrap().to_owned();

    // Creating a request appends no report and starts nothing.
    let inspect = p.ok(&["run", "inspect", &run], "");
    assert_eq!(inspect["inspection"]["report_count"], 1);
    assert_eq!(inspect["inspection"]["pending_requests"][0]["last_phase"], Value::Null);

    // The owner's next hook receives and records delivery exactly once.
    let hook = p.ok(&["hook", "--harness", "claude_code"], r#"{"session_id":"sess-a","hook_event_name":"PreToolUse"}"#);
    assert_eq!(hook["pending_requests"][0]["request"]["request_id"], request_id.as_str());
    assert_eq!(hook["delivered"].as_array().unwrap().len(), 1);
    let hook = p.ok(&["hook", "--harness", "claude_code"], r#"{"session_id":"sess-a","hook_event_name":"PreToolUse"}"#);
    assert_eq!(hook["pending_requests"][0]["last_phase"], "delivered");
    assert!(hook["delivered"].as_array().unwrap().is_empty());

    // Only the owner session reports, and delivery cannot be self-reported.
    let out = p.run(&["control", "report", &request_id, "--session-id", "sess-b", "--phase", "acknowledged"], "");
    assert_eq!(out.json["error"]["code"], "conflict");
    let out = p.run(&["control", "report", &request_id, "--session-id", "sess-a", "--phase", "delivered"], "");
    assert_eq!(out.json["error"]["code"], "invalid_input");

    p.ok(&["control", "report", &request_id, "--session-id", "sess-a", "--phase", "acknowledged"], "");
    let pending = p.ok(&["control", "pending", "--session-id", "sess-a"], "");
    assert_eq!(pending["pending_requests"][0]["last_phase"], "acknowledged");

    // Outcome requires an explicit observed result; then the request resolves.
    let out = p.run(&["control", "report", &request_id, "--session-id", "sess-a", "--phase", "outcome_observed"], "");
    assert_eq!(out.json["error"]["code"], "invalid_input");
    p.ok(
        &["control", "report", &request_id, "--session-id", "sess-a", "--phase", "outcome_observed", "--outcome", "applied"],
        "",
    );
    assert!(p.ok(&["control", "pending", "--run-id", &run], "")["pending_requests"].as_array().unwrap().is_empty());

    let out = p.run(&["control", "request", "00000000-0000-4000-8000-0000000000ff", "--action", "cancel", "--actor", "a"], "");
    assert_eq!((out.code, out.json["error"]["code"].as_str()), (5, Some("not_found")));
}

#[test]
fn policy_redaction_export_and_prune() {
    let p = Project::new("policy");
    assert_eq!(p.ok(&["policy", "get"], "")["policy"]["full_transcript"], false);
    let out = p.run(&["prune"], "");
    assert_eq!((out.code, out.json["error"]["code"].as_str()), (5, Some("no_retention_policy")));

    p.ok(&["policy", "set", "-"], r#"{"retention_days": 1, "user_patterns": [{"id": "codename", "pattern": "PROJECT-[0-9]+"}]}"#);
    let run = p.open("sess-a");
    p.ok(&["hook", "--harness", "claude_code"], r#"{"session_id":"sess-a","hook_event_name":"PostToolUse","tool_input":"see PROJECT-42"}"#);
    let gaps = p.ok(&["run", "gaps", &run], "");
    assert_eq!(gaps["gaps"][0]["gap"]["reason"], "user_pattern");
    let export = p.ok(&["run", "export", &run], "");
    assert!(!export.to_string().contains("PROJECT-42"));

    let prune = p.ok(&["prune", "--now", "2999-01-01T00:00:00Z"], "");
    assert_eq!(prune["run_ids"][0], run.as_str());
    assert_eq!(p.ok(&["prune", "history"], "")["prunes"].as_array().unwrap().len(), 1);
}
