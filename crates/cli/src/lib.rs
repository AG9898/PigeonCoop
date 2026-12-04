// pigeoncoop CLI (FOUND-901, DEC-021): headless access to the shared recording,
// validation and query services. Contract: docs/INTEGRATION_CONTRACT.md §12.
//
// Every invocation writes exactly one JSON document to stdout (the machine
// output) and human diagnostics to stderr. Errors produce `ok: false` with a
// stable `code` and a nonzero exit status. Nothing here dispatches, retries or
// supervises real work: control requests are stored for the owner session and
// the CLI never reports them as executed.

use std::io::Read;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use uuid::Uuid;

use core_engine::validation::WorkflowValidator;
use event_model::report::{
    ControlAction, ControlOutcome, ControlPhase, ControlRequest, Harness, OwnerIdentity, RecordMode,
    ReportBody, ReportEnvelope, RequestOrigin, SourceTier, CONTROL_REQUEST_SCHEMA_VERSION, REPORT_SCHEMA_VERSION,
};
use persistence::recording::{AppendAck, RecordCursor, RecordError, Recorder, RunContext};
use persistence::redaction::CapturePolicy;
use persistence::sqlite::Db;
use workflow_model::workflow::WorkflowDefinition;

pub mod mcp;

/// Version of the stdout envelope (`cli_output_version`).
pub const CLI_OUTPUT_VERSION: u32 = 1;
/// Environment variable naming the project database.
pub const DB_ENV: &str = "PIGEONCOOP_DB";
/// Default database path relative to the working directory.
pub const DEFAULT_DB: &str = ".pigeoncoop/recording.db";
/// Activity event type appended by `run open`.
pub const RECORDING_OPENED: &str = "recording.opened";

pub const USAGE: &str = "usage: pigeoncoop [--db PATH] <command>
  workflow validate <FILE|->
  run open --workflow-id UUID --workflow-revision N --harness claude_code|codex --session-id ID
           [--run-id UUID] [--harness-version V] [--mode real|simulation] [--source hook|assistant_report]
  run list
  run inspect RUN_ID
  run history RUN_ID [--cursor LEGACY:REPORT] [--limit N]
  run gaps RUN_ID
  run export RUN_ID
  cycle reports CYCLE_ID
  report append [FILE|-]
  hook --harness claude_code|codex [--event NAME] [--session-id ID] [--report-id ID]   (payload on stdin)
  control request RUN_ID --action approve|reject|cancel|pause|resume --actor NAME
                  [--reason TEXT] [--target-revision REV] [--request-id UUID]
  control pending (--session-id ID | --run-id UUID)
  control report REQUEST_ID --session-id ID --phase acknowledged|declined|outcome_observed
                 [--outcome applied|not_applied|unknown] [--detail TEXT]
  policy get
  policy set [FILE|-]
  prune [--now RFC3339]
  prune history
  mcp                      (MCP server on stdio; see docs/INTEGRATION_CONTRACT.md §13)";

/// Stable error codes and their exit statuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    Internal,
    Usage,
    InvalidInput,
    WorkflowInvalid,
    Conflict,
    NotFound,
    NoRetentionPolicy,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorCode::Internal => "internal",
            ErrorCode::Usage => "usage",
            ErrorCode::InvalidInput => "invalid_input",
            ErrorCode::WorkflowInvalid => "workflow_invalid",
            ErrorCode::Conflict => "conflict",
            ErrorCode::NotFound => "not_found",
            ErrorCode::NoRetentionPolicy => "no_retention_policy",
        }
    }

    pub fn exit_code(self) -> i32 {
        match self {
            ErrorCode::Internal => 1,
            ErrorCode::Usage => 2,
            ErrorCode::InvalidInput | ErrorCode::WorkflowInvalid => 3,
            ErrorCode::Conflict => 4,
            ErrorCode::NotFound | ErrorCode::NoRetentionPolicy => 5,
        }
    }
}

#[derive(Debug)]
pub struct CliError {
    pub code: ErrorCode,
    pub message: String,
    pub details: Option<Value>,
}

impl CliError {
    fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), details: None }
    }
    fn usage(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Usage, message)
    }
    fn invalid(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidInput, message)
    }
}

impl From<RecordError> for CliError {
    fn from(e: RecordError) -> Self {
        let code = match &e {
            RecordError::Invalid(_) | RecordError::Policy(_) => ErrorCode::InvalidInput,
            RecordError::Conflict(_) | RecordError::RunContextConflict { .. } => ErrorCode::Conflict,
            RecordError::NoRetentionPolicy => ErrorCode::NoRetentionPolicy,
            _ => ErrorCode::Internal,
        };
        CliError::new(code, e.to_string())
    }
}

/// Result of one invocation: the exit status, the stdout document and stderr lines.
pub struct Outcome {
    pub exit_code: i32,
    pub stdout: Value,
    pub diagnostics: Vec<String>,
}

/// Parsed arguments: positionals plus `--flag value` pairs.
struct Args {
    positional: Vec<String>,
    flags: Vec<(String, String)>,
}

impl Args {
    fn parse(raw: &[String]) -> Result<Self, CliError> {
        let mut positional = Vec::new();
        let mut flags = Vec::new();
        let mut it = raw.iter();
        while let Some(a) = it.next() {
            if let Some(name) = a.strip_prefix("--") {
                let (name, value) = match name.split_once('=') {
                    Some((n, v)) => (n.to_owned(), v.to_owned()),
                    None => {
                        let v = it.next().ok_or_else(|| CliError::usage(format!("--{name} needs a value")))?;
                        (name.to_owned(), v.clone())
                    }
                };
                flags.push((name, value));
            } else {
                positional.push(a.clone());
            }
        }
        Ok(Self { positional, flags })
    }

    fn flag(&self, name: &str) -> Option<&str> {
        self.flags.iter().rev().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    fn required(&self, name: &str) -> Result<&str, CliError> {
        self.flag(name).ok_or_else(|| CliError::usage(format!("missing --{name}")))
    }

    fn pos(&self, i: usize, what: &str) -> Result<&str, CliError> {
        self.positional.get(i).map(String::as_str).ok_or_else(|| CliError::usage(format!("missing {what}")))
    }

    fn reject_unknown(&self, allowed: &[&str]) -> Result<(), CliError> {
        for (n, _) in &self.flags {
            if n != "db" && !allowed.contains(&n.as_str()) {
                return Err(CliError::usage(format!("unknown flag --{n}")));
            }
        }
        Ok(())
    }
}

fn parse_uuid(value: &str, what: &str) -> Result<Uuid, CliError> {
    value.parse().map_err(|_| CliError::invalid(format!("{what} is not a UUID: {value}")))
}

/// Parse a snake_case enum value through its serde representation.
fn parse_enum<T: serde::de::DeserializeOwned>(value: &str, what: &str) -> Result<T, CliError> {
    serde_json::from_value(Value::String(value.to_owned()))
        .map_err(|_| CliError::invalid(format!("unsupported {what}: {value}")))
}

fn read_input(path: Option<&str>, stdin: &mut dyn Read) -> Result<String, CliError> {
    match path {
        None | Some("-") => {
            let mut s = String::new();
            stdin.read_to_string(&mut s).map_err(|e| CliError::invalid(format!("cannot read stdin: {e}")))?;
            Ok(s)
        }
        Some(p) => std::fs::read_to_string(p).map_err(|e| CliError::invalid(format!("cannot read {p}: {e}"))),
    }
}

fn parse_json<T: serde::de::DeserializeOwned>(text: &str, what: &str) -> Result<T, CliError> {
    serde_json::from_str(text).map_err(|e| CliError::invalid(format!("invalid {what}: {e}")))
}

fn to_json<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

/// Resolve the database path: `--db`, then `$PIGEONCOOP_DB`, then the default.
pub(crate) fn db_path_from(flag: Option<&str>, env_db: Option<String>) -> PathBuf {
    flag.map(PathBuf::from)
        .or_else(|| env_db.filter(|s| !s.is_empty()).map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from(DEFAULT_DB))
}

fn db_path(args: &Args, env_db: Option<String>) -> PathBuf {
    db_path_from(args.flag("db"), env_db)
}

fn open_db(path: &PathBuf) -> Result<Db, CliError> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|e| CliError::new(ErrorCode::Internal, format!("cannot create {}: {e}", parent.display())))?;
    }
    Db::open(path).map_err(|e| CliError::new(ErrorCode::Internal, format!("cannot open {}: {e}", path.display())))
}

/// Run one CLI invocation. `args` excludes the program name.
pub fn run(args: &[String], stdin: &mut dyn Read, env_db: Option<String>) -> Outcome {
    run_as(args, stdin, env_db, RequestOrigin::Cli)
}

/// Run one invocation of the shared command dispatcher on behalf of `origin`
/// (the CLI or the MCP server, FOUND-902). The origin only labels control
/// requests; every other operation and its output envelope is identical.
pub fn run_as(args: &[String], stdin: &mut dyn Read, env_db: Option<String>, origin: RequestOrigin) -> Outcome {
    let mut diagnostics = Vec::new();
    let parsed = Args::parse(args);
    let command = args.iter().filter(|a| !a.starts_with("--")).take(2).cloned().collect::<Vec<_>>().join(" ");
    let result = parsed.and_then(|a| dispatch(&a, stdin, env_db, origin, &mut diagnostics));
    match result {
        Ok(data) => Outcome {
            exit_code: 0,
            stdout: json!({ "cli_output_version": CLI_OUTPUT_VERSION, "ok": true, "command": command, "data": data }),
            diagnostics,
        },
        Err(e) => {
            diagnostics.push(format!("pigeoncoop: {}: {}", e.code.as_str(), e.message));
            if e.code == ErrorCode::Usage {
                diagnostics.push(USAGE.to_owned());
            }
            let mut error = json!({ "code": e.code.as_str(), "message": e.message });
            if let Some(d) = e.details {
                error["details"] = d;
            }
            Outcome {
                exit_code: e.code.exit_code(),
                stdout: json!({ "cli_output_version": CLI_OUTPUT_VERSION, "ok": false, "command": command, "error": error }),
                diagnostics,
            }
        }
    }
}

fn dispatch(
    args: &Args,
    stdin: &mut dyn Read,
    env_db: Option<String>,
    origin: RequestOrigin,
    diag: &mut Vec<String>,
) -> Result<Value, CliError> {
    let group = args.pos(0, "command")?;
    // Workflow validation needs no database.
    if group == "workflow" {
        return match args.pos(1, "workflow subcommand")? {
            "validate" => {
                args.reject_unknown(&[])?;
                workflow_validate(args.positional.get(2).map(String::as_str), stdin)
            }
            other => Err(CliError::usage(format!("unknown workflow subcommand `{other}`"))),
        };
    }
    if !matches!(group, "run" | "cycle" | "report" | "hook" | "control" | "policy" | "prune") {
        return Err(CliError::usage(format!("unknown command `{group}`")));
    }
    let path = db_path(args, env_db);
    diag.push(format!("pigeoncoop: database {}", path.display()));
    let db = open_db(&path)?;
    let rec = Recorder::new(&db);
    let sub = args.positional.get(1).map(String::as_str);

    match (group, sub) {
        ("run", Some("open")) => run_open(args, &rec),
        ("run", Some("list")) => {
            args.reject_unknown(&[])?;
            Ok(json!({ "runs": to_json(&rec.list_runs()?) }))
        }
        ("run", Some("inspect")) => {
            args.reject_unknown(&[])?;
            let run_id = parse_uuid(args.pos(2, "RUN_ID")?, "RUN_ID")?;
            Ok(json!({ "context": to_json(&rec.run_context(run_id)?), "inspection": to_json(&rec.inspect_run(run_id)?) }))
        }
        ("run", Some("history")) => run_history(args, &rec),
        ("run", Some("gaps")) => {
            args.reject_unknown(&[])?;
            let run_id = parse_uuid(args.pos(2, "RUN_ID")?, "RUN_ID")?;
            Ok(json!({ "run_id": run_id, "gaps": to_json(&rec.redaction_gaps(run_id)?) }))
        }
        ("run", Some("export")) => {
            args.reject_unknown(&[])?;
            let run_id = parse_uuid(args.pos(2, "RUN_ID")?, "RUN_ID")?;
            Ok(to_json(&rec.export_run(run_id)?))
        }
        ("cycle", Some("reports")) => {
            args.reject_unknown(&[])?;
            let cycle_id = parse_uuid(args.pos(2, "CYCLE_ID")?, "CYCLE_ID")?;
            Ok(json!({ "cycle_id": cycle_id, "reports": to_json(&rec.task_cycle_reports(cycle_id)?) }))
        }
        ("report", Some("append")) => {
            args.reject_unknown(&[])?;
            report_append(args.positional.get(2).map(String::as_str), stdin, &rec)
        }
        ("hook", _) => hook(args, stdin, &rec),
        ("control", Some("request")) => control_request(args, &rec, origin),
        ("control", Some("pending")) => control_pending(args, &rec),
        ("control", Some("report")) => control_report(args, &rec),
        ("policy", Some("get")) => {
            args.reject_unknown(&[])?;
            Ok(json!({ "policy": to_json(&rec.capture_policy()?) }))
        }
        ("policy", Some("set")) => {
            args.reject_unknown(&[])?;
            let text = read_input(args.positional.get(2).map(String::as_str), stdin)?;
            let policy: CapturePolicy = parse_json(&text, "capture policy")?;
            rec.set_capture_policy(&policy)?;
            Ok(json!({ "policy": to_json(&rec.capture_policy()?) }))
        }
        ("prune", Some("history")) => {
            args.reject_unknown(&[])?;
            Ok(json!({ "prunes": to_json(&rec.prune_history()?) }))
        }
        ("prune", None) => {
            args.reject_unknown(&["now"])?;
            let now = match args.flag("now") {
                Some(t) => DateTime::parse_from_rfc3339(t)
                    .map_err(|_| CliError::invalid(format!("--now is not RFC 3339: {t}")))?
                    .with_timezone(&Utc),
                None => Utc::now(),
            };
            Ok(to_json(&rec.prune(now)?))
        }
        (g, s) => Err(CliError::usage(format!("unknown subcommand `{g} {}`", s.unwrap_or("")))),
    }
}

fn workflow_validate(path: Option<&str>, stdin: &mut dyn Read) -> Result<Value, CliError> {
    let text = read_input(path, stdin)?;
    let workflow: WorkflowDefinition = parse_json(&text, "workflow definition")?;
    let result = WorkflowValidator::new().validate_to_result(&workflow);
    if result.is_valid {
        Ok(json!({ "workflow_id": workflow.workflow_id, "version": workflow.version, "is_valid": true, "errors": [] }))
    } else {
        Err(CliError {
            code: ErrorCode::WorkflowInvalid,
            message: format!("workflow has {} validation error(s)", result.errors.len()),
            details: Some(json!({ "workflow_id": workflow.workflow_id, "errors": to_json(&result.errors) })),
        })
    }
}

fn run_open(args: &Args, rec: &Recorder<'_>) -> Result<Value, CliError> {
    args.reject_unknown(&[
        "workflow-id", "workflow-revision", "harness", "session-id", "run-id", "harness-version", "mode", "source",
    ])?;
    let run_id = match args.flag("run-id") {
        Some(r) => parse_uuid(r, "--run-id")?,
        None => Uuid::new_v4(),
    };
    let workflow_id = parse_uuid(args.required("workflow-id")?, "--workflow-id")?;
    let workflow_revision: u32 = args
        .required("workflow-revision")?
        .parse()
        .map_err(|_| CliError::invalid("--workflow-revision must be a non-negative integer"))?;
    let owner = OwnerIdentity {
        harness: parse_enum::<Harness>(args.required("harness")?, "harness")?,
        harness_version: args.flag("harness-version").map(str::to_owned),
        session_id: args.required("session-id")?.to_owned(),
        worker_session_id: None,
    };
    let mode: RecordMode = parse_enum(args.flag("mode").unwrap_or("real"), "mode")?;
    let source: SourceTier = parse_enum(args.flag("source").unwrap_or("assistant_report"), "source")?;
    if !matches!(source, SourceTier::Hook | SourceTier::AssistantReport) {
        return Err(CliError::invalid("--source must be hook or assistant_report"));
    }

    // Re-opening a run by its owner is idempotent; anyone else is refused.
    if let Some(ctx) = rec.run_context(run_id)? {
        if ctx.owner.harness == owner.harness
            && ctx.owner.session_id == owner.session_id
            && ctx.workflow_id == workflow_id
            && ctx.workflow_revision == workflow_revision
            && ctx.mode == mode
        {
            return Ok(json!({ "run_id": run_id, "created": false, "context": to_json(&ctx) }));
        }
        return Err(CliError::new(
            ErrorCode::Conflict,
            format!("run {run_id} is already recorded with a different owner, workflow revision or mode"),
        ));
    }

    let report = ReportEnvelope {
        schema_version: REPORT_SCHEMA_VERSION,
        report_id: format!("{RECORDING_OPENED}:{run_id}"),
        source,
        mode,
        owner,
        run_id,
        workflow_id,
        workflow_revision,
        task_cycle: None,
        produced_at: Utc::now(),
        causation_id: None,
        correlation_id: None,
        body: ReportBody::Activity { event_type: RECORDING_OPENED.to_owned(), node_id: None, payload: json!({}) },
        evidence: Vec::new(),
        redactions: Vec::new(),
        coverage: Vec::new(),
    };
    let ack = rec.append_report(&report)?;
    Ok(json!({ "run_id": run_id, "created": true, "ack": to_json(&ack), "context": to_json(&rec.run_context(run_id)?) }))
}

/// Cursor text form: `LEGACY:REPORT` (both last-seen sequences, `0:0` = start).
fn parse_cursor(text: &str) -> Result<RecordCursor, CliError> {
    let bad = || CliError::invalid(format!("--cursor must be LEGACY:REPORT, got {text}"));
    let (l, r) = text.split_once(':').ok_or_else(bad)?;
    Ok(RecordCursor { legacy: l.parse().map_err(|_| bad())?, report: r.parse().map_err(|_| bad())? })
}

fn run_history(args: &Args, rec: &Recorder<'_>) -> Result<Value, CliError> {
    args.reject_unknown(&["cursor", "limit"])?;
    let run_id = parse_uuid(args.pos(2, "RUN_ID")?, "RUN_ID")?;
    let cursor = args.flag("cursor").map(parse_cursor).transpose()?.unwrap_or_default();
    let limit: u32 = match args.flag("limit") {
        Some(l) => l.parse().ok().filter(|n| *n > 0).ok_or_else(|| CliError::invalid("--limit must be >= 1"))?,
        None => 500,
    };
    let records = rec.run_records(run_id, cursor, limit)?;
    let mut next = cursor;
    for r in &records {
        next.advance(r.position);
    }
    Ok(json!({
        "run_id": run_id,
        "cursor": format!("{}:{}", cursor.legacy, cursor.report),
        "next_cursor": format!("{}:{}", next.legacy, next.report),
        // A full page may have more; an empty or short page is caught up for now.
        "may_have_more": records.len() as u32 == limit,
        "records": to_json(&records),
    }))
}

fn report_append(path: Option<&str>, stdin: &mut dyn Read, rec: &Recorder<'_>) -> Result<Value, CliError> {
    let text = read_input(path, stdin)?;
    let value: Value = parse_json(&text, "report JSON")?;
    let items = match value {
        Value::Array(items) => items,
        other => vec![other],
    };
    let mut acks = Vec::new();
    for (index, item) in items.into_iter().enumerate() {
        let outcome = parse_json::<ReportEnvelope>(&item.to_string(), "report envelope")
            .and_then(|r| rec.append_report(&r).map(|ack| (r, ack)).map_err(CliError::from));
        match outcome {
            Ok((r, ack)) => acks.push(json!({ "index": index, "report_id": r.report_id, "run_id": r.run_id, "ack": to_json(&ack) })),
            Err(mut e) => {
                // Earlier items stay durably accepted; report them with the failure.
                e.details = Some(json!({ "failed_index": index, "accepted": acks }));
                return Err(e);
            }
        }
    }
    Ok(json!({ "acks": acks }))
}

fn json_str<'a>(payload: &'a Value, key: &str) -> Option<&'a str> {
    payload.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// Hook handler: append the harness payload as `hook` activity on the session's
/// run, record delivery of pending control requests, and return them so the
/// harness-specific hook wrapper can block or surface them (ADAPT-901).
fn hook(args: &Args, stdin: &mut dyn Read, rec: &Recorder<'_>) -> Result<Value, CliError> {
    args.reject_unknown(&["harness", "event", "session-id", "report-id"])?;
    let harness: Harness = parse_enum(args.required("harness")?, "harness")?;
    let text = read_input(None, stdin)?;
    let payload: Value = if text.trim().is_empty() { json!({}) } else { parse_json(&text, "hook payload")? };
    let session_id = args
        .flag("session-id")
        .or_else(|| json_str(&payload, "session_id"))
        .ok_or_else(|| CliError::invalid("hook payload has no session_id; pass --session-id"))?
        .to_owned();
    let event = args
        .flag("event")
        .or_else(|| json_str(&payload, "hook_event_name"))
        .ok_or_else(|| CliError::invalid("hook payload has no hook_event_name; pass --event"))?
        .to_owned();

    let Some(ctx) = rec.latest_run_for_session(&session_id)? else {
        // Not an error: sessions without an open recording are simply not recorded.
        return Ok(json!({ "recorded": false, "reason": "no_open_run", "session_id": session_id, "pending_requests": [] }));
    };
    if ctx.owner.harness != harness {
        return Err(CliError::new(ErrorCode::Conflict, format!("session {session_id} is recorded for a different harness")));
    }

    let report_id = args.flag("report-id").map(str::to_owned).unwrap_or_else(|| format!("hook:{}", Uuid::new_v4()));
    let activity = hook_report(&ctx, report_id.clone(), ReportBody::Activity {
        event_type: format!("hook.{event}"),
        node_id: None,
        payload,
    });
    let ack = rec.append_report(&activity)?;

    // Record delivery once per request (deterministic id, never re-sent).
    let pending = rec.pending_requests_for_session(&session_id)?;
    let mut delivered = Vec::new();
    for p in pending.iter().filter(|p| p.last_phase.is_none()) {
        let id = format!("control-delivered:{}", p.request.request_id);
        if rec.report_sequence(&id)?.is_some() {
            continue;
        }
        let Some(req_ctx) = rec.run_context(p.request.run_id)? else { continue };
        let report = hook_report(&req_ctx, id, ReportBody::Control {
            request_id: p.request.request_id,
            phase: ControlPhase::Delivered,
            outcome: None,
            detail: Some(format!("delivered by {event} hook")),
        });
        let ack = rec.append_report(&report)?;
        delivered.push(json!({ "request_id": p.request.request_id, "ack": to_json(&ack) }));
    }
    Ok(json!({
        "recorded": true,
        "run_id": ctx.run_id,
        "report_id": report_id,
        "ack": to_json(&ack),
        "pending_requests": to_json(&pending),
        "delivered": delivered,
    }))
}

fn hook_report(ctx: &RunContext, report_id: String, body: ReportBody) -> ReportEnvelope {
    ReportEnvelope {
        schema_version: REPORT_SCHEMA_VERSION,
        report_id,
        source: SourceTier::Hook,
        mode: ctx.mode,
        owner: ctx.owner.clone(),
        run_id: ctx.run_id,
        workflow_id: ctx.workflow_id,
        workflow_revision: ctx.workflow_revision,
        task_cycle: None,
        produced_at: Utc::now(),
        causation_id: None,
        correlation_id: None,
        body,
        evidence: Vec::new(),
        redactions: Vec::new(),
        coverage: Vec::new(),
    }
}

fn control_request(args: &Args, rec: &Recorder<'_>, origin: RequestOrigin) -> Result<Value, CliError> {
    args.reject_unknown(&["action", "actor", "reason", "target-revision", "request-id"])?;
    let run_id = parse_uuid(args.pos(2, "RUN_ID")?, "RUN_ID")?;
    let ctx = rec
        .run_context(run_id)?
        .ok_or_else(|| CliError::new(ErrorCode::NotFound, format!("run {run_id} has no recorded owner")))?;
    let request = ControlRequest {
        schema_version: CONTROL_REQUEST_SCHEMA_VERSION,
        request_id: match args.flag("request-id") {
            Some(r) => parse_uuid(r, "--request-id")?,
            None => Uuid::new_v4(),
        },
        run_id,
        owner_session_id: ctx.owner.session_id.clone(),
        action: parse_enum::<ControlAction>(args.required("action")?, "action")?,
        origin,
        actor: args.required("actor")?.to_owned(),
        target_revision: args.flag("target-revision").map(str::to_owned),
        reason: args.flag("reason").map(str::to_owned),
        created_at: Utc::now(),
    };
    let ack = rec.create_control_request(&request)?;
    Ok(json!({
        "request": to_json(&request),
        "ack": to_json(&ack),
        // Stored for the owner session only; nothing has been delivered or executed.
        "state": "requested",
    }))
}

fn control_pending(args: &Args, rec: &Recorder<'_>) -> Result<Value, CliError> {
    args.reject_unknown(&["session-id", "run-id"])?;
    let pending = match (args.flag("session-id"), args.flag("run-id")) {
        (Some(s), None) => rec.pending_requests_for_session(s)?,
        (None, Some(r)) => rec.inspect_run(parse_uuid(r, "--run-id")?)?.pending_requests,
        _ => return Err(CliError::usage("pass exactly one of --session-id or --run-id")),
    };
    Ok(json!({ "pending_requests": to_json(&pending) }))
}

fn control_report(args: &Args, rec: &Recorder<'_>) -> Result<Value, CliError> {
    args.reject_unknown(&["session-id", "phase", "outcome", "detail"])?;
    let request_id = parse_uuid(args.pos(2, "REQUEST_ID")?, "REQUEST_ID")?;
    let request = rec
        .control_request(request_id)?
        .ok_or_else(|| CliError::new(ErrorCode::NotFound, format!("control request {request_id} not found")))?;
    let session_id = args.required("session-id")?;
    if session_id != request.owner_session_id {
        return Err(CliError::new(ErrorCode::Conflict, "only the owner session can report on its control request"));
    }
    let phase: ControlPhase = parse_enum(args.required("phase")?, "phase")?;
    if phase == ControlPhase::Delivered {
        return Err(CliError::invalid("delivery is recorded by the hook handler, not reported"));
    }
    let outcome = args.flag("outcome").map(|o| parse_enum::<ControlOutcome>(o, "outcome")).transpose()?;
    let ctx = rec
        .run_context(request.run_id)?
        .ok_or_else(|| CliError::new(ErrorCode::NotFound, format!("run {} has no recorded owner", request.run_id)))?;
    let phase_name = to_json(&phase).as_str().unwrap_or_default().to_owned();
    let report_id = format!("control-{phase_name}:{request_id}");
    if let Some(sequence) = rec.report_sequence(&report_id)? {
        return Ok(json!({ "report_id": report_id, "ack": to_json(&AppendAck::Duplicate { sequence }) }));
    }
    let mut report = hook_report(&ctx, report_id.clone(), ReportBody::Control {
        request_id,
        phase,
        outcome,
        detail: args.flag("detail").map(str::to_owned),
    });
    // Acknowledgment and outcome are the owner's assertions, not captured evidence.
    report.source = SourceTier::AssistantReport;
    let ack = rec.append_report(&report)?;
    Ok(json!({ "report_id": report_id, "ack": to_json(&ack) }))
}
