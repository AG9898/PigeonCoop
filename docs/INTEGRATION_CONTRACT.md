# Assistant Integration Contract

**Accepted target requirements, 2026-10-27 (DEC-014), refined 2026-12-04
(DEC-017). Not an implemented API, except where a section says implemented
(§10 redaction, §11 recorder, §12 headless CLI, §13 MCP server).**

v1 supports Claude Code and Codex. Integration follows shared conventions (Agent
Skills SKILL.md, AGENTS.md, hook-style lifecycle events) so further harnesses can
be added as capture profiles later.

This document defines responsibilities shared by the skill, CLI, MCP server,
Rust recorder, and optional viewers. Concrete command/tool names, wire fields,
transport details, and schema migrations must be specified before implementation.
The current desktop API is documented in [TAURI_IPC_CONTRACT.md](TAURI_IPC_CONTRACT.md).

## 1. Ownership

| Component | Owns | Must not imply |
|---|---|---|
| Assistant session + skill | Real dispatch, workers, routing, permissions, retries, task limits, execution outcomes | A report alone proves its claims |
| Rust recording/application layer | Validation, accepted event order, persistence, projections, queries | It executes or supervises real work after the owner exits |
| CLI and MCP | Access to shared recording, query, and request operations | Separate schedulers or inconsistent histories |
| Desktop and terminal workspaces | Inspection and explicit requests to the owner | UI state or a button click confirms execution |
| Mock simulator | Explicit mock transitions and bounded mock cycles | A real command ran or a result was predicted |

A real run has an identified assistant owner and a pinned workflow revision.
An MCP host session, a viewer process, and an assistant execution owner are
different identities. Restarting a recorder/viewer does not adopt ownership.
Ownership transfer/resumption requires an explicit reconciled handoff; automatic
takeover, retry, or re-dispatch is outside the initial contract.

## 2. Operations to expose

These are capabilities, not finalized command/tool names:

- register/import and validate workflow definitions and revisions;
- open an owner-associated recording for a selected project/workspace;
- submit structured lifecycle, routing, command, worker-summary, review, and
  verification reports with references to collected evidence;
- list/query projects, plans, task snapshots, cycles, runs, events, and artifacts;
- read a stable history page and subscribe/follow from a durable position;
- submit an approval/rejection/cancellation request to the owning assistant;
- acknowledge/reject requests and report their observed execution outcomes;
- run a clearly isolated mock simulation;
- open a desktop or terminal viewer attached to a project, run, or simulation.

CLI machine output must remain parseable; progress/diagnostics use a separate
channel. MCP stdio must contain only protocol messages. Plain CLI recording and
query operations must work in CI/redirected terminals without a TTY or display.

## 3. Reporting and durable state

Reports must identify their owner, source, run, workflow revision, and applicable
task/cycle/step attempt. Every record carries one source tier (DEC-017):

| Tier | Produced by | Meaning |
|---|---|---|
| `hook` | Harness lifecycle hook (tool use, stop, subagent stop, session start) | Captured by the harness, independent of the model's own claims |
| `transcript` | Harness session transcript file | Captured record of the session; may be partial or rotated |
| `artifact` | Files, diffs, check output collected by the adapter | Evidence that exists on disk at capture time |
| `assistant_report` | Skill/CLI/MCP report submitted by the assistant | An assertion; never shown as independently verified |

Hooks and transcripts are the primary capture path; assistant reports fill in
intent and summaries. Control requests created by clients are not evidence and
carry an origin (`cli`, `mcp`, `desktop`, `terminal`) instead of a tier (DEC-018). A capability a harness lacks is recorded as missing
coverage. OpenTelemetry ingestion is a possible later source, not a v1 dependency.

The shared Rust layer validates identities, report shapes, and lifecycle
transitions before append. Retried delivery must be idempotent; conflicting
content under the same report identity (`report_id`) is rejected (DEC-018). Acknowledgment means durable
acceptance. Rejected reports do not partly change projections.

Persist a stable per-run replay order independent of producer timestamps.
Concurrent CLI/MCP/viewer processes must not create separate run owners,
duplicate accepted reports, or reorder persisted history on reconnect. Backfill
then follow using a cursor/deduplication contract.

Write coordination (DEC-017): every CLI, MCP, hook and viewer process opens the
project SQLite database directly in WAL mode with a busy timeout. Report identity
uniqueness and per-run sequence allocation happen inside the append transaction.
No recorder daemon is required in v1; adding one later grants no authority to
dispatch real work.

## 4. Partial coverage and interrupted owners

Record capture capabilities and gaps separately from execution status. A missing
heartbeat, lost MCP connection, or stopped owner process is evidence of lost
contact, not proof that a command succeeded, failed, or stopped running.

Keep the last accepted lifecycle state visible with an explicit stale/unknown
coverage indicator. Do not invent a new persisted run status in a UI component.
Reconciliation may append an evidenced outcome or explicit interruption record
through the versioned contract; it must not rewrite old events. Do not promise
live child-process recovery for arbitrary assistant harnesses.

## 5. Review and control requests

Distinguish request creation, delivery, owner acknowledgment, and observed result.

Delivery (DEC-017): requests are stored as pending records for a session. The
harness hooks for that session (pre-tool and stop events) read pending requests
and block the next action, halt the loop or surface the request to the owner, then
record delivery. Acknowledgment and the observed outcome are separate reports. No
push channel into a running assistant session is assumed; a session whose hooks
never run leaves the request undelivered.
A cancellation click is pending until acknowledged and execution stopping is
reported; loss of contact leaves that request unresolved. An acknowledged
cancellation request is not proof that all child processes have exited.

Record a human decision with the actor and reviewed artifact/task revision.
The owner consumes the decision according to its skill/harness permissions.
The recorder does not manufacture approval, bypass an assistant permission
prompt, or mark a task done because a request was sent. A viewer must not start
a replacement agent when no owner is available. CLI/MCP availability does not
grant authorization to publish changes.

## 6. Canonical task-cycle contract

The built-in template follows project-plan -> edit-workboard -> ralphloop with
start-task workers. Preserve the installed repository skill contracts, including
dependency readiness, one task per worker, doc/test gates, and publish policy.
Use project-specific paths and schema configuration rather than hardcoded board
fields from this repository.

The owner checks an explicit iteration or completed-task bound before dispatch,
launches one fresh worker per cycle, validates its summary, and halts on failure,
blocking, malformed/missing summary, no progress, or the bound.

Worker summaries (DEC-017) are versioned JSON validated against a published JSON
Schema, requested through schema-constrained headless output where the harness
supports it (`claude -p --json-schema`, `codex exec --output-schema`). The old
`RALPH-SUMMARY` text trailer is a legacy fallback. Each cycle runs in its own git
worktree and branch from a recorded base commit; cycles stay sequential in v1 and
merging back requires the publish authorization above. Record each
cycle and its task/run references separately from a node retry attempt.

The board remains a planning/execution artifact maintained by the skill/worker.
Rust may index snapshots and references but cannot silently mutate task status.
Observe board revisions so historical task dependencies remain explainable.

## 7. Project evidence

Link plan/document revisions, task snapshots/dependencies, runs/cycles, outputs,
artifacts, changed files/diffs, and verification commands/results. Preserve
source references and distinguish missing, skipped, failed, and passed checks.

File-change evidence for a worker cycle is its worktree branch diff against the
recorded base commit. Outside a worker worktree, a dirty tree before a task is not
evidence that the task changed every dirty file: capture a baseline when
available and mark attribution limits when it is not. Missing check output cannot be displayed as a pass. Redaction and external
artifact retention must not silently turn absent content into complete replay.

## 8. Real execution, mock simulation, and replay

Real execution belongs to the assistant. Simulation belongs to a mock-only Rust
driver with explicit outcomes for routing, review, retry, and bound tests.
Replay is read-only projection of a stored record. Select and label these modes
explicitly; do not infer simulation from provider names or empty commands.

The simulation driver must have no path to real agent/shell/network executors or
project writes. Application-owned simulation storage is allowed and separate
from real run history. A mock approval is never a real human approval. Do not
automatically convert a simulation into a real run.

Implemented (ENGINE-900, DEC-022): `simulation::simulate_workflow` and
`simulate_task_loop` take explicit `MockScript`/`TaskLoopSpec` input plus a
`SimulationContext` (simulation run id, requesting owner, logical clock).
`SimulationStore` claims a dedicated database (`pigeoncoop.store_kind =
simulation`, refused if it holds real runs), records traces as
`mode: simulation` activity reports and replays them read-only. Unscripted
review gates stop the simulation rather than approving. No CLI/MCP command
exposes simulation yet.

## 9. Platforms and optional clients

Native Windows and Linux are v1 requirements. Headless skill/CLI/MCP use cannot
depend on Tauri, a display server, or WebKit development/runtime packages.
Desktop remains Tauri + React/TypeScript; terminal rendering remains Rust with
a toolkit chosen at implementation time.

The planned Rust visual runtime samples actor visits/interactions and sprite
clips from accepted projections. It owns presentation only, never dispatch or
workflow lifecycle. Approach animations cannot gate outcomes or invent chatter.
Drawing-backend choice is independent of playback; terminal clients may use
cell/text equivalents. Reconnect/seek reconstructs the selected scene instead
of running a stale animation queue.

Shell selection, argv/quoting, paths, PTYs, signals/process trees, cancellation,
and file-change capture require explicit OS contracts and native tests. Current
`sh -c` adapters are legacy behavior, not a cross-platform guarantee. Windows
UI-to-WSL execution is not a first-release requirement.

## 10. Privacy, redaction and retention

Redact before persisting (DEC-017): built-in secret/token patterns, user-defined
patterns and path globs; environment variable values are never stored. Each
redaction is recorded as a typed gap so replay and evidence views show that
content was removed. Full transcript capture is opt-in per project. Retention is
configurable with an explicit prune command; exports apply the same redaction.
All data stays on the local machine.

Implemented (FOUND-903, DEC-020) in `persistence::redaction` and `Recorder`:
`append_report` sanitizes every report before validation, identity checks and
storage, so no caller can persist unredacted content. Rules cover strings under
`/body` and `/coverage`: values inside `env`/`environment` objects and literal
values of sensitive process environment variables (`environment_value`), project
path globs matched against `path`/`file`/`file_path` keys (`path_glob`, sibling
content removed), built-in secret/token patterns (`secret_pattern`) and project
regexes (`user_pattern`). Each removal appends a `RedactionGap` (pointer, reason,
rule id, byte count; never the text or pattern), visible through `run_records`,
`redaction_gaps` and `inspect_run.redaction_count`. The project `CapturePolicy`
lives in settings key `capture_policy` (`full_transcript` default false,
`retention_days` default unset = keep). With transcript capture off, transcript-tier
activity payloads are dropped and `transcript` coverage is `partial`.
`prune(now)` deletes report/control-request rows only for runs whose newest
record is past the cutoff and records itself in `retention_prunes`/`pruned_runs`
(`inspect_run.pruned_by`); it is refused without a retention policy. `export_run`
re-applies redaction, including to legacy events. CLI/MCP surfaces for policy,
prune and export are `pigeoncoop policy get|set`, `pigeoncoop prune [history]` and
`pigeoncoop run export` (FOUND-901, §12) and the MCP tools `policy_get`,
`policy_set`, `prune`, `prune_history` and `run_export` (FOUND-902, §13).

## 11. Compatibility and open implementation details

EVENT-900 (DEC-018) defines the versioned wire contract for owner, source tier,
mode, coverage, redaction gaps, evidence references, task cycles, worker
summaries and control requests: Rust types in `crates/event-model/src/report.rs`
and `worker_summary.rs`, JSON Schemas in `schemas/*.v1.schema.json` with examples,
and the additive SQLite migration `002_assistant_reports.sql`. See
[EVENT_SCHEMA.md](EVENT_SCHEMA.md) §7. The shared append/inspection service is
`persistence::recording::Recorder` (FOUND-900, DEC-019): WAL + busy-timeout write
coordination, idempotent appends with gapless per-run sequences, a merged
legacy/report view with a durable cursor, and read-time coverage, lost-contact
and pending-request projections. The headless CLI and hook handler over it are
specified in §12 (FOUND-901) and the MCP server in §13 (FOUND-902); per-harness
capture profiles remain pending (ADAPT-901).

Retain legacy desktop workflows and traces, mark their provenance/capture
coverage as legacy/unspecified, and do not invent source evidence. Keep current
binary/package names until an explicit rename. Exact wire names, local IPC,
terminal toolkit, and installer layout remain scoped implementation decisions.

## 12. Headless CLI (implemented, FOUND-901, DEC-021)

Binary `pigeoncoop` (crate `crates/cli`, package `pigeoncoop-cli`). It depends only
on the shared Rust crates and works with redirected stdio, no TTY and no display.

**Database:** `--db PATH`, else `$PIGEONCOOP_DB`, else `./.pigeoncoop/recording.db`.

**Output:** exactly one JSON line on stdout per invocation; diagnostics on stderr.

```json
{"cli_output_version":1,"ok":true,"command":"run history","data":{...}}
{"cli_output_version":1,"ok":false,"command":"run open","error":{"code":"conflict","message":"..."}}
```

| Exit | `error.code` |
|---|---|
| 0 | (success) |
| 1 | `internal` |
| 2 | `usage` |
| 3 | `invalid_input`, `workflow_invalid` (`details.errors` lists validator errors) |
| 4 | `conflict` (report identity, pinned run context, non-owner control report) |
| 5 | `not_found`, `no_retention_policy` |

**Commands:**

| Command | Operation |
|---|---|
| `workflow validate <FILE\|->` | Validate a workflow definition (no database) |
| `run open --workflow-id --workflow-revision --harness --session-id [--run-id --harness-version --mode --source]` | Open an owner-associated recording; idempotent for the same owner |
| `run list` / `run inspect RUN_ID` | Pinned run contexts; derived inspection (coverage, contact, pending requests, redactions, prunes) |
| `run history RUN_ID [--cursor L:R] [--limit N]` | Merged records after the cursor; returns `next_cursor` and `may_have_more` |
| `run gaps RUN_ID` / `run export RUN_ID` | Redaction gaps; redacted export |
| `cycle reports CYCLE_ID` | Reports of one task cycle |
| `report append [FILE\|-]` | Append one envelope or an array; per-item acks, `details.failed_index` on error |
| `hook --harness H [--event --session-id --report-id]` | Hook entry point (payload on stdin) |
| `control request RUN_ID --action --actor [--reason --target-revision --request-id]` | Store a request for the run owner; returns `state: "requested"` |
| `control pending (--session-id \| --run-id)` | Unresolved requests |
| `control report REQUEST_ID --session-id --phase [--outcome --detail]` | Owner reports `acknowledged`, `declined` or `outcome_observed` |
| `policy get` / `policy set [FILE\|-]` | Capture policy |
| `prune [--now RFC3339]` / `prune history` | Retention prune and its record |

**Run context.** The first report of a run pins owner (harness + session id),
workflow id/revision and mode; later reports that differ are rejected inside the
append transaction. `run open` appends a `recording.opened` activity report.

**Hook handler.** Reads the harness payload, uses its `session_id` and
`hook_event_name`, appends a `hook`-tier `hook.<event>` activity to the session's
most recently active run, records `delivered` once per pending request (source
`hook`) and returns all pending requests for the session. Without a recorded
run it returns `recorded: false` (exit 0) and stores nothing. It never decides
to block; the ADAPT-901 capture profile maps its output to harness responses.

**Cursors.** `LEGACY:REPORT` holds the last-seen legacy and report sequences
(`0:0` = start). Re-reading with the returned `next_cursor` after reconnecting
yields only newer records, without gaps or duplicates.

**Control requests.** Creating a request appends no report and runs nothing.
Delivery is recorded only by the hook handler; acknowledgment and outcome only
by the owner session (`assistant_report` tier). No command starts, resumes or
replaces an agent.

## 13. MCP server (implemented, FOUND-902, DEC-023)

`pigeoncoop [--db PATH] mcp` serves MCP over stdio (module `crates/cli/src/mcp.rs`).
The database resolves as in §12 (`--db`, `$PIGEONCOOP_DB`, default). Harness
configuration: `{"command": "pigeoncoop", "args": ["mcp"]}`.

**Protocol version.** Pinned target: MCP specification **2025-11-25**. `initialize`
must carry `protocolVersion`; the server answers with the same value when it is
`2025-11-25` or `2025-06-18`, otherwise with `2025-11-25` (the client disconnects
if it cannot use it) and logs the mismatch on stderr. Before `initialize` only
`ping` is served (`-32600` otherwise); a second `initialize` is refused. Server
capabilities: `tools` only (`listChanged: false`). Resources, prompts, MCP Apps
views and the tasks extension are not offered in v1.

**Transport.** Newline-delimited JSON-RPC 2.0. stdout carries only protocol
messages (one per line); diagnostics, including the shared dispatcher's
`pigeoncoop: database ...` lines, go to stderr. Batches (arrays) get `-32600`;
unparsable lines `-32700` with `id: null`; unknown methods `-32601`; unknown tools
or malformed `tools/call` params `-32602`. EOF on stdin ends the server with
exit 0.

**Tools.** Each tool is a typed schema over one §12 command and runs the same
dispatcher (`run_as`), so validation, redaction, pinning and idempotency are
shared, not reimplemented. Arguments are snake_case versions of the CLI flags and
positionals; `additionalProperties` is false and the database cannot be chosen
per call.

| Tool | CLI command | Annotations |
|---|---|---|
| `workflow_validate {workflow}` | `workflow validate` | read-only |
| `run_open {workflow_id, workflow_revision, harness, session_id, run_id?, harness_version?, mode?, source?}` | `run open` | idempotent |
| `run_list`, `run_inspect {run_id}`, `run_history {run_id, cursor?, limit?}`, `run_gaps {run_id}`, `run_export {run_id}` | `run ...` | read-only |
| `cycle_reports {cycle_id}` | `cycle reports` | read-only |
| `report_append {report: object \| array}` | `report append` | idempotent by `report_id` |
| `control_request {run_id, action, actor, reason?, target_revision?, request_id?}` | `control request` (origin `mcp`) | not idempotent |
| `control_pending {session_id? \| run_id?}` | `control pending` | read-only |
| `control_report {request_id, session_id, phase, outcome?, detail?}` | `control report` | idempotent |
| `policy_get`, `policy_set {policy}` | `policy get\|set` | read-only / idempotent |
| `prune {now?}`, `prune_history` | `prune [history]` | destructive / read-only |

The hook handler is not an MCP tool (harness hooks invoke the CLI), and no tool
starts, resumes, retries or replaces an agent; desktop `start_run` handlers are
not adapted.

**Results.** `structuredContent` is exactly the §12 output envelope
(`cli_output_version`, `ok`, `command`, `data` or `error`); `content[0].text` is
the same JSON as text. `isError` is `true` whenever `ok` is false, with the §12
`error.code` (tool-argument problems use `usage`). Exit statuses do not apply.

**Control phases.** `control_request` returns `state: "requested"` and appends no
report. `control_report` accepts `acknowledged`, `declined` or `outcome_observed`
(with `outcome`) only from the request's owner session; `delivered` is not
accepted (recorded by hooks only). No tool approves on anyone's behalf.

**Connection lifecycle.** The server keeps no run, owner or session identity:
the MCP host session is not the run owner (§1). Every tool call opens the
database and appends through the `Recorder`, so a lost connection loses nothing
already acknowledged, a reconnect (new process) resumes with `run_history` from
the last `next_cursor`, re-sent reports return `duplicate` acks, and opening or
reporting into an existing run from another session is a `conflict`. Losing the
connection is not evidence about the run (§4).
