// pigeoncoop MCP server (FOUND-902, DEC-023): the CLI's shared command
// dispatcher exposed as MCP tools over stdio. Contract:
// docs/INTEGRATION_CONTRACT.md §13.
//
// Transport: newline-delimited JSON-RPC 2.0 on stdin/stdout. stdout carries
// only protocol messages; diagnostics go to stderr. The server keeps no run,
// owner or session state between calls: every tool call opens the project
// database, runs exactly the code path of the matching CLI command and returns
// the same output envelope. A lost or restarted connection therefore cannot
// adopt a run, and re-sent reports dedupe by `report_id` in the recorder.

use std::io::{BufRead, Write};
use std::path::PathBuf;

use event_model::report::RequestOrigin;
use serde_json::{json, Map, Value};

use crate::{db_path_from, run_as, Args, ErrorCode, CLI_OUTPUT_VERSION};

/// MCP specification revision this server targets (pinned, see DEC-023).
pub const MCP_PROTOCOL_VERSION: &str = "2025-11-25";
/// Revisions accepted from a client's `initialize`; the first is preferred.
/// 2025-06-18 is accepted because the subset used here (initialize, ping,
/// tools/list, tools/call with `structuredContent`) is unchanged.
pub const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &[MCP_PROTOCOL_VERSION, "2025-06-18"];

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

const INSTRUCTIONS: &str = "PigeonCoop recording tools. The calling assistant session owns execution; \
these tools record reports, query recorded projections and store control requests for a run's owner. \
A control request is only a request: delivery is recorded by the owner's hooks, and acknowledgment and \
observed outcome are separate reports from the owner session (control_report). Nothing here runs, \
approves or resumes work.";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Str,
    Int,
    Obj,
    ObjOrArray,
}

struct Param {
    name: &'static str,
    kind: Kind,
    required: bool,
    values: &'static [&'static str],
    description: &'static str,
}

const fn p(name: &'static str, kind: Kind, required: bool, description: &'static str) -> Param {
    Param { name, kind, required, values: &[], description }
}

const fn e(name: &'static str, required: bool, values: &'static [&'static str], description: &'static str) -> Param {
    Param { name, kind: Kind::Str, required, values, description }
}

/// One MCP tool: a typed schema over one CLI command.
struct Tool {
    name: &'static str,
    title: &'static str,
    description: &'static str,
    /// CLI command words, e.g. `["run", "open"]`.
    command: &'static [&'static str],
    /// Params passed as positional arguments, in order.
    positional: &'static [&'static str],
    /// Param serialized as JSON and passed on the command's stdin.
    input: Option<&'static str>,
    read_only: bool,
    destructive: bool,
    idempotent: bool,
    params: &'static [Param],
}

const HARNESSES: &[&str] = &["claude_code", "codex"];

const TOOLS: &[Tool] = &[
    Tool {
        name: "workflow_validate",
        title: "Validate workflow definition",
        description: "Validate a workflow definition. Needs no database. Errors use code workflow_invalid with details.errors.",
        command: &["workflow", "validate"],
        positional: &[],
        input: Some("workflow"),
        read_only: true,
        destructive: false,
        idempotent: true,
        params: &[p("workflow", Kind::Obj, true, "WorkflowDefinition JSON")],
    },
    Tool {
        name: "run_open",
        title: "Open owner recording",
        description: "Open a recording for a run owned by the calling assistant session. Pins owner, workflow revision and mode; idempotent for the same owner, conflict for anyone else. Does not start any work.",
        command: &["run", "open"],
        positional: &[],
        input: None,
        read_only: false,
        destructive: false,
        idempotent: true,
        params: &[
            p("workflow_id", Kind::Str, true, "Workflow UUID"),
            p("workflow_revision", Kind::Int, true, "Pinned workflow revision"),
            e("harness", true, HARNESSES, "Owning harness"),
            p("session_id", Kind::Str, true, "Owning assistant session id"),
            p("run_id", Kind::Str, false, "Run UUID (generated when omitted)"),
            p("harness_version", Kind::Str, false, "Harness version"),
            e("mode", false, &["real", "simulation"], "Record mode (default real)"),
            e("source", false, &["hook", "assistant_report"], "Source tier of the opening report (default assistant_report)"),
        ],
    },
    Tool {
        name: "run_list",
        title: "List runs",
        description: "List pinned run contexts.",
        command: &["run", "list"],
        positional: &[],
        input: None,
        read_only: true,
        destructive: false,
        idempotent: true,
        params: &[],
    },
    Tool {
        name: "run_inspect",
        title: "Inspect run",
        description: "Run context plus derived inspection: coverage, contact, pending requests, redactions, prunes.",
        command: &["run", "inspect"],
        positional: &["run_id"],
        input: None,
        read_only: true,
        destructive: false,
        idempotent: true,
        params: &[p("run_id", Kind::Str, true, "Run UUID")],
    },
    Tool {
        name: "run_history",
        title: "Read run history page",
        description: "Merged records after a cursor. Returns next_cursor and may_have_more; re-reading with next_cursor after reconnecting yields only newer records.",
        command: &["run", "history"],
        positional: &["run_id"],
        input: None,
        read_only: true,
        destructive: false,
        idempotent: true,
        params: &[
            p("run_id", Kind::Str, true, "Run UUID"),
            p("cursor", Kind::Str, false, "LEGACY:REPORT cursor (default 0:0)"),
            p("limit", Kind::Int, false, "Page size (default 500)"),
        ],
    },
    Tool {
        name: "run_gaps",
        title: "List redaction gaps",
        description: "Redaction gaps recorded for a run.",
        command: &["run", "gaps"],
        positional: &["run_id"],
        input: None,
        read_only: true,
        destructive: false,
        idempotent: true,
        params: &[p("run_id", Kind::Str, true, "Run UUID")],
    },
    Tool {
        name: "run_export",
        title: "Export run",
        description: "Redacted export of a run.",
        command: &["run", "export"],
        positional: &["run_id"],
        input: None,
        read_only: true,
        destructive: false,
        idempotent: true,
        params: &[p("run_id", Kind::Str, true, "Run UUID")],
    },
    Tool {
        name: "cycle_reports",
        title: "List task-cycle reports",
        description: "Reports of one task cycle.",
        command: &["cycle", "reports"],
        positional: &["cycle_id"],
        input: None,
        read_only: true,
        destructive: false,
        idempotent: true,
        params: &[p("cycle_id", Kind::Str, true, "Task cycle UUID")],
    },
    Tool {
        name: "report_append",
        title: "Append reports",
        description: "Append one report envelope or an array. Idempotent by report_id; conflicting content under an existing report_id is rejected. Recording a report does not verify its claims.",
        command: &["report", "append"],
        positional: &[],
        input: Some("report"),
        read_only: false,
        destructive: false,
        idempotent: true,
        params: &[p("report", Kind::ObjOrArray, true, "ReportEnvelope v1 object or array of them")],
    },
    Tool {
        name: "control_request",
        title: "Request control action",
        description: "Store a control request for the run's owner session (origin mcp). Returns state requested: nothing is delivered, approved or executed by this call.",
        command: &["control", "request"],
        positional: &["run_id"],
        input: None,
        read_only: false,
        destructive: false,
        idempotent: false,
        params: &[
            p("run_id", Kind::Str, true, "Run UUID"),
            e("action", true, &["approve", "reject", "cancel", "pause", "resume"], "Requested action"),
            p("actor", Kind::Str, true, "Human or client requesting the action"),
            p("reason", Kind::Str, false, "Reason"),
            p("target_revision", Kind::Str, false, "Reviewed artifact/task revision"),
            p("request_id", Kind::Str, false, "Request UUID (generated when omitted)"),
        ],
    },
    Tool {
        name: "control_pending",
        title: "List pending control requests",
        description: "Unresolved control requests for one session or one run (pass exactly one).",
        command: &["control", "pending"],
        positional: &[],
        input: None,
        read_only: true,
        destructive: false,
        idempotent: true,
        params: &[
            p("session_id", Kind::Str, false, "Owner session id"),
            p("run_id", Kind::Str, false, "Run UUID"),
        ],
    },
    Tool {
        name: "control_report",
        title: "Report control request phase",
        description: "Owner session reports acknowledged, declined or outcome_observed (with outcome) for its own request. Delivery is recorded only by hooks.",
        command: &["control", "report"],
        positional: &["request_id"],
        input: None,
        read_only: false,
        destructive: false,
        idempotent: true,
        params: &[
            p("request_id", Kind::Str, true, "Control request UUID"),
            p("session_id", Kind::Str, true, "Owner session id"),
            e("phase", true, &["acknowledged", "declined", "outcome_observed"], "Reported phase"),
            e("outcome", false, &["applied", "not_applied", "unknown"], "Observed outcome (required for outcome_observed)"),
            p("detail", Kind::Str, false, "Detail"),
        ],
    },
    Tool {
        name: "policy_get",
        title: "Get capture policy",
        description: "Project capture policy (redaction rules, transcript capture, retention).",
        command: &["policy", "get"],
        positional: &[],
        input: None,
        read_only: true,
        destructive: false,
        idempotent: true,
        params: &[],
    },
    Tool {
        name: "policy_set",
        title: "Set capture policy",
        description: "Replace the project capture policy.",
        command: &["policy", "set"],
        positional: &[],
        input: Some("policy"),
        read_only: false,
        destructive: false,
        idempotent: true,
        params: &[p("policy", Kind::Obj, true, "CapturePolicy JSON")],
    },
    Tool {
        name: "prune",
        title: "Prune expired runs",
        description: "Delete runs past the retention policy and record the prune. Refused without a retention policy.",
        command: &["prune"],
        positional: &[],
        input: None,
        read_only: false,
        destructive: true,
        idempotent: false,
        params: &[p("now", Kind::Str, false, "RFC 3339 reference time (default now)")],
    },
    Tool {
        name: "prune_history",
        title: "List prunes",
        description: "Recorded retention prunes.",
        command: &["prune", "history"],
        positional: &[],
        input: None,
        read_only: true,
        destructive: false,
        idempotent: true,
        params: &[],
    },
];

fn tool_descriptor(t: &Tool) -> Value {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for param in t.params {
        let mut schema = match param.kind {
            Kind::Str => json!({ "type": "string" }),
            Kind::Int => json!({ "type": "integer", "minimum": 0 }),
            Kind::Obj => json!({ "type": "object" }),
            Kind::ObjOrArray => json!({ "type": ["object", "array"] }),
        };
        if !param.values.is_empty() {
            schema["enum"] = json!(param.values);
        }
        schema["description"] = json!(param.description);
        properties.insert(param.name.to_owned(), schema);
        if param.required {
            required.push(param.name);
        }
    }
    json!({
        "name": t.name,
        "title": t.title,
        "description": t.description,
        "inputSchema": { "type": "object", "properties": properties, "required": required, "additionalProperties": false },
        "annotations": {
            "readOnlyHint": t.read_only,
            "destructiveHint": t.destructive,
            "idempotentHint": t.idempotent,
            "openWorldHint": false,
        },
    })
}

/// Names of the exposed tools, in listing order.
pub fn tool_names() -> Vec<&'static str> {
    TOOLS.iter().map(|t| t.name).collect()
}

/// A tool-argument error, reported as a tool execution error envelope.
fn arg_error(command: &str, code: ErrorCode, message: String) -> Value {
    json!({
        "cli_output_version": CLI_OUTPUT_VERSION,
        "ok": false,
        "command": command,
        "error": { "code": code.as_str(), "message": message },
    })
}

/// Translate tool arguments into the CLI argv and stdin for `tool`.
fn to_invocation(t: &Tool, args: &Map<String, Value>, db: &PathBuf) -> Result<(Vec<String>, String), String> {
    for key in args.keys() {
        if !t.params.iter().any(|p| p.name == key) {
            return Err(format!("unknown argument `{key}`"));
        }
    }
    let mut argv: Vec<String> = t.command.iter().map(|s| (*s).to_owned()).collect();
    let mut flags = Vec::new();
    let mut stdin = String::new();
    // Positionals first, in declared order, then flags.
    for name in t.positional {
        let param = t.params.iter().find(|p| p.name == *name).expect("declared positional");
        match args.get(*name) {
            Some(v) => {
                let s = scalar(param, v)?;
                if s.starts_with('-') {
                    return Err(format!("`{name}` must not start with '-'"));
                }
                argv.push(s);
            }
            None if param.required => return Err(format!("missing required argument `{name}`")),
            None => {}
        }
    }
    for param in t.params {
        if t.positional.contains(&param.name) {
            continue;
        }
        let Some(v) = args.get(param.name) else {
            if param.required {
                return Err(format!("missing required argument `{}`", param.name));
            }
            continue;
        };
        if t.input == Some(param.name) {
            let ok = match param.kind {
                Kind::Obj => v.is_object(),
                Kind::ObjOrArray => v.is_object() || v.is_array(),
                _ => false,
            };
            if !ok {
                return Err(format!("`{}` must be a JSON {}", param.name, if param.kind == Kind::Obj { "object" } else { "object or array" }));
            }
            stdin = v.to_string();
        } else {
            // `--name=value` keeps values that start with "--" unambiguous.
            flags.push(format!("--{}={}", param.name.replace('_', "-"), scalar(param, v)?));
        }
    }
    argv.extend(flags);
    argv.push(format!("--db={}", db.display()));
    Ok((argv, stdin))
}

fn scalar(param: &Param, v: &Value) -> Result<String, String> {
    match (param.kind, v) {
        (Kind::Str, Value::String(s)) => {
            if !param.values.is_empty() && !param.values.contains(&s.as_str()) {
                return Err(format!("`{}` must be one of {}", param.name, param.values.join(", ")));
            }
            Ok(s.clone())
        }
        (Kind::Int, Value::Number(n)) if n.is_u64() => Ok(n.to_string()),
        (Kind::Int, _) => Err(format!("`{}` must be a non-negative integer", param.name)),
        _ => Err(format!("`{}` must be a string", param.name)),
    }
}

/// Execute one tool through the shared dispatcher. Returns the CLI output
/// envelope (identical to what `pigeoncoop <command>` prints) and diagnostics.
pub fn call_tool(name: &str, args: &Map<String, Value>, db: &PathBuf) -> Option<(Value, Vec<String>)> {
    let tool = TOOLS.iter().find(|t| t.name == name)?;
    let command = tool.command.join(" ");
    Some(match to_invocation(tool, args, db) {
        Ok((argv, stdin)) => {
            let outcome = run_as(&argv, &mut stdin.as_bytes(), None, RequestOrigin::Mcp);
            (outcome.stdout, outcome.diagnostics)
        }
        Err(message) => (arg_error(&command, ErrorCode::Usage, message), Vec::new()),
    })
}

/// Connection state of one stdio session. Holds no run or owner identity.
#[derive(Default)]
struct Session {
    protocol_version: Option<String>,
}

fn response(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error_response(id: Value, code: i64, message: impl Into<String>, data: Option<Value>) -> Value {
    let mut error = json!({ "code": code, "message": message.into() });
    if let Some(d) = data {
        error["data"] = d;
    }
    json!({ "jsonrpc": "2.0", "id": id, "error": error })
}

/// Handle one incoming line. Returns the response to write, if any.
fn handle_line(line: &str, session: &mut Session, db: &PathBuf, diag: &mut dyn Write) -> Option<Value> {
    let msg: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => return Some(error_response(Value::Null, PARSE_ERROR, format!("parse error: {e}"), None)),
    };
    let Some(obj) = msg.as_object() else {
        // JSON-RPC batches are not part of MCP since 2025-06-18.
        return Some(error_response(Value::Null, INVALID_REQUEST, "expected a single JSON-RPC object", None));
    };
    let id = obj.get("id").cloned();
    let method = obj.get("method").and_then(Value::as_str);
    if obj.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return id.map(|id| error_response(id, INVALID_REQUEST, "jsonrpc must be \"2.0\"", None));
    }
    let Some(method) = method else {
        // A response from the client; this server sends no requests.
        return None;
    };
    let Some(id) = id else {
        // Notifications: initialized, cancelled, ... need no response.
        if method == "notifications/initialized" && session.protocol_version.is_none() {
            let _ = writeln!(diag, "pigeoncoop mcp: initialized notification before initialize");
        }
        return None;
    };
    let params = obj.get("params").cloned().unwrap_or_else(|| json!({}));

    match method {
        "initialize" => {
            if session.protocol_version.is_some() {
                return Some(error_response(id, INVALID_REQUEST, "already initialized", None));
            }
            let Some(requested) = params.get("protocolVersion").and_then(Value::as_str) else {
                return Some(error_response(id, INVALID_PARAMS, "initialize requires protocolVersion", None));
            };
            // Same version if supported, otherwise our pinned version; the client
            // disconnects if it cannot use it (MCP lifecycle, version negotiation).
            let chosen = if SUPPORTED_PROTOCOL_VERSIONS.contains(&requested) { requested } else { MCP_PROTOCOL_VERSION };
            if chosen != requested {
                let _ = writeln!(diag, "pigeoncoop mcp: client requested unsupported protocol {requested}; offering {chosen}");
            }
            session.protocol_version = Some(chosen.to_owned());
            Some(response(id, json!({
                "protocolVersion": chosen,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "pigeoncoop", "title": "PigeonCoop recorder", "version": env!("CARGO_PKG_VERSION") },
                "instructions": INSTRUCTIONS,
            })))
        }
        "ping" => Some(response(id, json!({}))),
        _ if session.protocol_version.is_none() => {
            Some(error_response(id, INVALID_REQUEST, "server not initialized: send initialize first", None))
        }
        "tools/list" => Some(response(id, json!({ "tools": TOOLS.iter().map(tool_descriptor).collect::<Vec<_>>() }))),
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return Some(error_response(id, INVALID_PARAMS, "tools/call requires name", None));
            };
            let args = match params.get("arguments") {
                None | Some(Value::Null) => Map::new(),
                Some(Value::Object(m)) => m.clone(),
                Some(_) => return Some(error_response(id, INVALID_PARAMS, "arguments must be an object", None)),
            };
            let Some((envelope, diagnostics)) = call_tool(name, &args, db) else {
                return Some(error_response(id, INVALID_PARAMS, format!("unknown tool: {name}"), None));
            };
            for line in diagnostics {
                let _ = writeln!(diag, "{line}");
            }
            let is_error = envelope["ok"] != Value::Bool(true);
            Some(response(id, json!({
                "content": [{ "type": "text", "text": envelope.to_string() }],
                "structuredContent": envelope,
                "isError": is_error,
            })))
        }
        other => Some(error_response(id, METHOD_NOT_FOUND, format!("method not found: {other}"), None)),
    }
}

/// Whether `args` (program name excluded) select `pigeoncoop [--db PATH] mcp`.
pub fn is_mcp_invocation(args: &[String]) -> bool {
    Args::parse(args).map(|a| a.positional.first().map(String::as_str) == Some("mcp")).unwrap_or(false)
}

/// Entry point for `pigeoncoop [--db PATH] mcp` on process stdio.
pub fn main_with_args(args: &[String], env_db: Option<String>) -> i32 {
    let stderr = std::io::stderr();
    let mut diag = stderr.lock();
    let parsed = match Args::parse(args) {
        Ok(a) => a,
        Err(e) => {
            let _ = writeln!(diag, "pigeoncoop mcp: {}", e.message);
            return ErrorCode::Usage.exit_code();
        }
    };
    if parsed.positional.len() != 1 || parsed.reject_unknown(&[]).is_err() {
        let _ = writeln!(diag, "pigeoncoop mcp: usage: pigeoncoop [--db PATH] mcp");
        return ErrorCode::Usage.exit_code();
    }
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    serve(parsed.flag("db"), env_db, &mut stdin.lock(), &mut stdout.lock(), &mut diag)
}

/// Serve MCP over the given streams until input closes. `db_flag`/`env_db`
/// resolve the project database exactly like the CLI. Returns the exit status.
pub fn serve(db_flag: Option<&str>, env_db: Option<String>, input: &mut dyn BufRead, output: &mut dyn Write, diag: &mut dyn Write) -> i32 {
    let db = db_path_from(db_flag, env_db);
    let _ = writeln!(diag, "pigeoncoop mcp: protocol {MCP_PROTOCOL_VERSION}, database {}", db.display());
    let mut session = Session::default();
    let mut line = String::new();
    loop {
        line.clear();
        match input.read_line(&mut line) {
            Ok(0) => return 0,
            Ok(_) => {}
            Err(e) => {
                let _ = writeln!(diag, "pigeoncoop mcp: read error: {e}");
                return 1;
            }
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(reply) = handle_line(trimmed, &mut session, &db, diag) {
            // serde_json never emits raw newlines, so one message is one line.
            if writeln!(output, "{reply}").and_then(|_| output.flush()).is_err() {
                return 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> PathBuf {
        PathBuf::from("/nonexistent/never-opened.db")
    }

    fn call(session: &mut Session, msg: Value) -> Option<Value> {
        handle_line(&msg.to_string(), session, &db(), &mut Vec::new())
    }

    #[test]
    fn version_negotiation_and_initialization_gate() {
        let mut s = Session::default();
        let r = call(&mut s, json!({"jsonrpc":"2.0","id":1,"method":"tools/list"})).unwrap();
        assert_eq!(r["error"]["code"], INVALID_REQUEST);
        let r = call(&mut s, json!({"jsonrpc":"2.0","id":2,"method":"ping"})).unwrap();
        assert_eq!(r["result"], json!({}));

        let r = call(&mut s, json!({"jsonrpc":"2.0","id":3,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"t","version":"0"}}})).unwrap();
        assert_eq!(r["result"]["protocolVersion"], MCP_PROTOCOL_VERSION);
        let r = call(&mut s, json!({"jsonrpc":"2.0","id":4,"method":"initialize","params":{"protocolVersion":MCP_PROTOCOL_VERSION}})).unwrap();
        assert_eq!(r["error"]["message"], "already initialized");

        let mut s = Session::default();
        let r = call(&mut s, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}})).unwrap();
        assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
        assert!(call(&mut s, json!({"jsonrpc":"2.0","method":"notifications/initialized"})).is_none());
        let r = call(&mut s, json!({"jsonrpc":"2.0","id":2,"method":"tools/list"})).unwrap();
        assert_eq!(r["result"]["tools"].as_array().unwrap().len(), TOOLS.len());
    }

    #[test]
    fn malformed_messages_get_protocol_errors() {
        let mut s = Session::default();
        let r = handle_line("{nope", &mut s, &db(), &mut Vec::new()).unwrap();
        assert_eq!(r["error"]["code"], PARSE_ERROR);
        assert_eq!(r["id"], Value::Null);
        let r = handle_line("[]", &mut s, &db(), &mut Vec::new()).unwrap();
        assert_eq!(r["error"]["code"], INVALID_REQUEST);
        call(&mut s, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":MCP_PROTOCOL_VERSION}}));
        let r = call(&mut s, json!({"jsonrpc":"2.0","id":2,"method":"resources/list"})).unwrap();
        assert_eq!(r["error"]["code"], METHOD_NOT_FOUND);
        let r = call(&mut s, json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"start_run"}})).unwrap();
        assert_eq!(r["error"]["code"], INVALID_PARAMS);
    }

    #[test]
    fn tool_arguments_map_to_cli_invocations() {
        let tool = TOOLS.iter().find(|t| t.name == "control_request").unwrap();
        let args = json!({"run_id": "00000000-0000-4000-8000-000000000001", "action": "cancel", "actor": "a", "reason": "--x=y"});
        let (argv, stdin) = to_invocation(tool, args.as_object().unwrap(), &db()).unwrap();
        assert_eq!(
            argv,
            ["control", "request", "00000000-0000-4000-8000-000000000001", "--action=cancel", "--actor=a", "--reason=--x=y", "--db=/nonexistent/never-opened.db"]
        );
        assert!(stdin.is_empty());

        for (bad, msg) in [
            (json!({"action": "cancel", "actor": "a"}), "missing required argument `run_id`"),
            (json!({"run_id": "--db=x", "action": "cancel", "actor": "a"}), "`run_id` must not start with '-'"),
            (json!({"run_id": "r", "action": "approve_all", "actor": "a"}), "`action` must be one of approve, reject, cancel, pause, resume"),
            (json!({"run_id": "r", "action": "cancel", "actor": "a", "db": "/tmp/other"}), "unknown argument `db`"),
        ] {
            assert_eq!(to_invocation(tool, bad.as_object().unwrap(), &db()).unwrap_err(), msg);
        }

        let tool = TOOLS.iter().find(|t| t.name == "report_append").unwrap();
        let (_, stdin) = to_invocation(tool, json!({"report": [{"a": 1}]}).as_object().unwrap(), &db()).unwrap();
        assert_eq!(stdin, r#"[{"a":1}]"#);
    }

    #[test]
    fn every_tool_maps_to_a_cli_command_and_hook_is_not_exposed() {
        for t in TOOLS {
            assert!(crate::USAGE.contains(&t.command.join(" ")), "{} has no CLI command", t.name);
            for name in t.positional.iter().chain(t.input.iter()) {
                assert!(t.params.iter().any(|p| p.name == *name));
            }
        }
        assert!(!tool_names().iter().any(|n| n.contains("hook") || n.contains("start")));
    }
}
