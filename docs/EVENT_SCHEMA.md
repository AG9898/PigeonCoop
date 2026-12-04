# Event Schema

## DEC-014 transition status (2026-10-27)

The envelope, event families, and implemented payloads below remain the existing
desktop trace contract. No schema/type/migration changes accompany this product
reframe. For the accepted assistant-owned target, Rust validates and projects
reported activity; it does not independently verify every assistant claim.

Before shipping ingestion, specify versioned provenance/source, owner identity,
workflow/board revision links, task-cycle identity, capture coverage/gaps,
evidence references, real/simulation mode, and correlated control-request,
acknowledgment, and observed-outcome data. These are requirements, not fields to
silently insert into today's payloads. Examples and compatibility migrations
must land with matching Rust types and JSON schemas.

Reports require idempotent acceptance and stable durable replay order independent
of producer timestamps. Missing owner contact is coverage metadata, not a new UI-
invented lifecycle transition. A reported verification pass differs from captured
command evidence. Task cycles differ from node retries. Simulation records must
never imply actual file edits, verification, or human approval.

DEC-017 adds requirements for that versioned contract: a source tier on every
record (`hook`, `transcript`, `artifact`, `assistant_report`), typed redaction
gaps, worktree base/branch references for task cycles, and a versioned JSON
Schema for worker summaries. EVENT-900 implements these as a **separate versioned
report contract** (section 7, DEC-018) alongside the unchanged legacy envelope.
The shared append/inspection service is `persistence::recording::Recorder`
(FOUND-900, DEC-019); clients that produce reports are follow-up tasks (FOUND-901,
ADAPT-901). The desktop still writes only legacy events.

Preserve legacy traces without backfilling invented ownership, complete coverage,
or outcomes. See [INTEGRATION_CONTRACT.md](INTEGRATION_CONTRACT.md), DEC-014 and DEC-017.

## 1. Purpose

The event model is the backbone of monitoring and replay. Every important execution transition should be captured as a typed event.

This document defines the initial event taxonomy and payload expectations for v1.

---

## 2. Core event envelope

Suggested base shape:

```json
{
  "event_id": "550e8400-e29b-41d4-a716-446655440000",
  "run_id": "550e8400-e29b-41d4-a716-446655440001",
  "workflow_id": "550e8400-e29b-41d4-a716-446655440002",
  "node_id": "550e8400-e29b-41d4-a716-446655440003",
  "event_type": "node.started",
  "timestamp": "2026-03-07T16:00:00Z",
  "causation_id": "550e8400-e29b-41d4-a716-446655440004",
  "correlation_id": "550e8400-e29b-41d4-a716-446655440005",
  "payload": {}
}
```

All ID fields are UUIDs (v4). `node_id`, `causation_id`, and `correlation_id` are nullable.

### Notes
- `node_id` is optional for run-level events.
- `causation_id` should point to the event that directly triggered this one when applicable.
- `correlation_id` groups related events across a single action chain.
- The `RunEvent` struct in `crates/event-model/src/event.rs` provides typed constructors: `from_run_kind`, `from_node_kind`, `from_routing_kind`, `from_review_kind`, and `from_guardrail_kind`. These populate `event_type` and `payload` automatically from the variant. `CommandEventKind` and `AgentEventKind` do not yet have envelope constructors — callers must build the envelope manually.

---

## 3. Event families

### 3.1 Workflow events
- `workflow.created`
- `workflow.updated`
- `workflow.validated`
- `workflow.imported`
- `workflow.exported`

### 3.2 Run lifecycle events
- `run.created`
- `run.validation_started`
- `run.validation_passed`
- `run.validation_failed`
- `run.started`
- `run.paused`
- `run.resumed`
- `run.succeeded`
- `run.failed`
- `run.cancelled`

### 3.3 Node lifecycle events
- `node.queued`
- `node.started`
- `node.waiting`
- `node.succeeded`
- `node.failed`
- `node.cancelled`
- `node.skipped`
- `node.retry_scheduled`

### 3.4 Routing events
- `edge.routed`
- `router.evaluated`
- `router.branch_selected`
- `router.no_match`

### 3.5 Command / tool execution events
- `command.prepared`
- `command.started`
- `command.stdout`
- `command.stderr`
- `command.completed`
- `command.failed`

Implemented in `crates/event-model/src/command_events.rs` as typed payload structs and `CommandEventKind` enum.

### 3.6 Agent interaction events
- `agent.request_prepared`
- `agent.started`
- `agent.output_received`
- `agent.awaiting_user`
- `agent.response`
- `agent.completed`
- `agent.failed`

Implemented in `crates/event-model/src/agent_events.rs` as typed payload structs and `AgentEventKind` enum.
`agent.response` is reserved for provider-normalized response summaries and may carry the same optional token fields as `agent.completed`; the current Rust adapter emits `agent.output_received` chunks plus `agent.completed`.
`agent.awaiting_user` is emitted only by interactive sessions (DEC-009) in `completion_mode: manual` when a turn ends and the session is held open for user steering. Raw PTY terminal bytes are **not** events — they stream over a dedicated Tauri channel (see TAURI_IPC_CONTRACT.md) and never enter the run event log; for interactive sessions `agent.output_received` carries transcript-derived assistant text.

### 3.7 Memory events
- `memory.read`
- `memory.write`
- `memory.snapshot_created`

Implemented in `crates/event-model/src/memory_events.rs` as `MemoryReadPayload`, `MemoryWritePayload`, `MemorySnapshotCreatedPayload`, and `MemoryEventKind` enum.

Memory scope (`MemoryScope`) mirrors the v1 scopes: `RunShared`, `NodeLocal`. Serializes as snake_case: `"run_shared"` or `"node_local"`.

### 3.8 Human review events
- `review.required`
- `review.approved`
- `review.rejected`
- `review.edited`
- `review.retry_requested`

Implemented in `crates/event-model/src/human_review_events.rs` as typed payload structs and `HumanReviewEventKind` enum.

### 3.9 Guardrail / budget events
- `guardrail.warning`
- `guardrail.exceeded`
- `budget.updated`

Implemented in `crates/event-model/src/guardrail_events.rs` as typed payload structs and `GuardrailEventKind` enum. Includes `GuardrailSeverity` (low/medium/high/critical) and `BudgetResource` (tokens/time/api_calls/retries) enums.

### 3.10 Run lifecycle events (implementation note)

Implemented in `crates/event-model/src/run_events.rs` as `RunEventKind` enum with 10 variants. The `RunEvent` base envelope is defined in `crates/event-model/src/event.rs`.

### 3.11 Node lifecycle events (implementation note)

Implemented in `crates/event-model/src/node_events.rs` as `NodeEventKind` enum with 8 variants.

### 3.12 Routing events (implementation note)

Implemented in `crates/event-model/src/routing_events.rs` as `RoutingEventKind` enum with 4 variants.

---

## 4. Event payload guidance

### 4.1 `node.started`
```json
{
  "node_type": "tool",
  "attempt": 1,
  "input_refs": ["mem:run_shared:task_brief"],
  "workspace_root": "/repo/path"
}
```

### 4.2 `command.started`
```json
{
  "command": "npm test",
  "shell": "bash",
  "cwd": "/repo/path",
  "timeout_ms": 300000
}
```

### 4.3 `command.completed`
```json
{
  "exit_code": 0,
  "duration_ms": 4123,
  "stdout_bytes": 12044,
  "stderr_bytes": 0
}
```

### 4.4 `router.branch_selected`
```json
{
  "router_node_id": "node_router_1",
  "selected_edge_ids": ["edge_ok"],
  "reason": "exit_code == 0"
}
```

### 4.5 `review.required`
```json
{
  "reason": "Tests failed after patch application",
  "blocking": true,
  "available_actions": ["approve", "reject", "retry", "edit_memory"]
}
```

### 4.6 Run lifecycle events

#### `run.created`
```json
{
  "workflow_id": "550e8400-e29b-41d4-a716-446655440002",
  "workflow_version": 1,
  "workspace_root": "/home/user/projects/my-repo"
}
```

#### `run.validation_started`
```json
{ "node_count": 4 }
```

#### `run.validation_passed`
```json
{ "node_count": 4 }
```

#### `run.validation_failed`
```json
{
  "reason": "missing start node",
  "errors": ["no start node found in workflow definition"]
}
```

#### `run.started`
```json
{ "node_count": 4 }
```

#### `run.paused`
```json
{
  "reason": "human review required",
  "waiting_node_ids": ["550e8400-e29b-41d4-a716-446655440003"]
}
```

#### `run.resumed`
```json
{ "resumed_by": "user@example.com" }
```
`resumed_by` is nullable.

#### `run.succeeded`
```json
{
  "duration_ms": 12345,
  "steps_executed": 4
}
```

#### `run.failed`
```json
{
  "reason": "tool node exited with code 1",
  "failed_node_id": "550e8400-e29b-41d4-a716-446655440003",
  "duration_ms": 5000
}
```
`failed_node_id` and `duration_ms` are nullable.

#### `run.cancelled`
```json
{
  "reason": "user requested cancel",
  "duration_ms": 1000
}
```
Both fields are nullable.

---

### 4.7 Remaining node lifecycle events

#### `node.queued`
```json
{ "node_type": "tool" }
```

#### `node.waiting`
```json
{ "reason": "human review required" }
```
`reason` is nullable.

#### `node.succeeded`
```json
{
  "attempt": 1,
  "duration_ms": 4321
}
```

#### `node.failed`
```json
{
  "attempt": 1,
  "reason": "exit code 1",
  "duration_ms": 1000
}
```
`duration_ms` is nullable.

#### `node.cancelled`
```json
{ "reason": "user cancelled run" }
```
`reason` is nullable.

#### `node.skipped`
```json
{ "reason": "router selected other branch" }
```
`reason` is nullable.

#### `node.retry_scheduled`
```json
{
  "attempt": 2,
  "delay_ms": 500,
  "reason": "exit code 1"
}
```

---

### 4.8 Remaining routing events

#### `edge.routed`
```json
{
  "edge_id": "edge_ok",
  "source_node_id": "node_router_1",
  "target_node_id": "node_tool_1"
}
```

#### `router.evaluated`
```json
{
  "router_node_id": "node_router_1",
  "candidates_evaluated": 2
}
```

#### `router.no_match`
```json
{
  "router_node_id": "node_router_1",
  "reason": "no condition matched exit_code 2"
}
```
`reason` is nullable.

---

### 4.9 Remaining command events

#### `command.prepared`
```json
{
  "command": "npm test",
  "shell": "bash",
  "cwd": "/repo/path",
  "timeout_ms": 300000
}
```
`timeout_ms` is nullable. Fields are identical to `command.started`.

#### `command.stdout`
```json
{
  "chunk": "PASS src/foo.test.ts\n",
  "byte_offset": 0
}
```
`chunk` is a UTF-8 string (lossy). May be a partial line.

#### `command.stderr`
```json
{
  "chunk": "warning: unused variable\n",
  "byte_offset": 0
}
```

#### `command.failed`
```json
{
  "reason": "timed out after 300000ms",
  "exit_code": null,
  "duration_ms": 300001,
  "stdout_bytes": 0,
  "stderr_bytes": 0
}
```
`exit_code` and `duration_ms` are nullable. `exit_code` is null when the process was killed or never started.

---

### 4.10 Agent events

#### `agent.request_prepared`
```json
{
  "provider": "claude-sonnet-4-6",
  "prompt_tokens": 1200,
  "memory_keys_used": ["task_brief", "repo_context"]
}
```
`prompt_tokens` is nullable.

#### `agent.started`
```json
{
  "provider": "claude/sonnet",
  "run_elapsed_ms": 250,
  "session_id": "6f9619ff-8b86-4d01-b42d-00cf4fc964ff"
}
```
`session_id` is nullable — it is set only for interactive sessions (DEC-009), where it is the `--session-id` UUID pinned on the claude CLI invocation (also the transcript filename stem).

#### `agent.awaiting_user`
```json
{
  "provider": "claude/opus",
  "session_id": "6f9619ff-8b86-4d01-b42d-00cf4fc964ff",
  "turn_elapsed_ms": 45210
}
```
Interactive sessions only, `completion_mode: manual`: the current turn has ended and the session is held open. The node is in `Waiting`; the run resumes when the user completes the node (Tauri `complete_agent_node`).

#### `agent.output_received`
```json
{
  "chunk": "Here is my plan:\n1. ...",
  "cumulative_chars": 22,
  "is_final": false
}
```

#### `agent.completed`
```json
{
  "provider": "claude-sonnet-4-6",
  "duration_ms": 3500,
  "input_tokens": 1200,
  "output_tokens": 400,
  "tokens_used": 1600,
  "context_limit": 200000,
  "output_memory_key": "plan_output"
}
```
`input_tokens`, `output_tokens`, `tokens_used`, `context_limit`, and `output_memory_key` are nullable. Runtime and replay UIs derive AgentNode context health as `tokens_used / context_limit`; when `tokens_used` is absent but `input_tokens`, `output_tokens`, and `context_limit` are present, consumers may derive `tokens_used` as `input_tokens + output_tokens`. Provider-normalized `agent.response` events use the same token fields when present.

#### `agent.failed`
```json
{
  "provider": "claude-sonnet-4-6",
  "reason": "rate limit exceeded",
  "error_code": "429",
  "duration_ms": null
}
```
`error_code` and `duration_ms` are nullable.

---

### 4.11 Memory events

Memory scope serializes as `"run_shared"` or `"node_local"`.

#### `memory.read`
```json
{
  "scope": "run_shared",
  "key": "task_brief",
  "found": true
}
```
`found` is false on a cache miss.

#### `memory.write`
```json
{
  "scope": "run_shared",
  "key": "plan_output",
  "value_type": "json",
  "value_bytes": 1024
}
```

#### `memory.snapshot_created`
```json
{
  "scope": "run_shared",
  "key_count": 5,
  "total_bytes": 8192
}
```

---

### 4.12 Remaining human review events

#### `review.approved`
```json
{ "comment": "Looks good, continuing." }
```
`comment` is nullable.

#### `review.rejected`
```json
{ "reason": "Output quality too low" }
```

#### `review.edited`
```json
{
  "edited_keys": ["task_brief", "constraints"],
  "comment": "Narrowed scope before retry"
}
```
`comment` is nullable.

#### `review.retry_requested`
```json
{
  "target_node_id": "node_tool_1",
  "comment": null
}
```
`comment` is nullable.

---

### 4.13 Guardrail and budget events

`GuardrailSeverity` serializes as `"low"` | `"medium"` | `"high"` | `"critical"`.
`BudgetResource` serializes as `"tokens"` | `"time"` | `"api_calls"` | `"retries"`.

#### `guardrail.warning`
```json
{
  "guardrail": "token_budget",
  "severity": "high",
  "message": "Token usage at 85% of limit",
  "current_value": 8500.0,
  "threshold": 10000.0
}
```

#### `guardrail.exceeded`
```json
{
  "guardrail": "time_limit",
  "message": "Run exceeded 5 minute time limit",
  "final_value": 305.0,
  "threshold": 300.0,
  "enforcement_action": "cancel_run"
}
```
`enforcement_action` is a string such as `"pause_run"`, `"fail_node"`, or `"cancel_run"`.

#### `budget.updated`
```json
{
  "resource": "tokens",
  "consumed": 4200.0,
  "limit": 10000.0,
  "remaining": 5800.0
}
```

---

## 5. Event quality requirements

Events should be:
- typed
- timestamped
- attributable to a run and optionally a node
- sufficiently detailed for replay
- stable enough for UI rendering and future export/import

The event model should avoid:
- UI-only event types leaking into engine history
- large opaque blobs with no typed structure
- lossy summaries that prevent later debugging

---

## 6. Replay requirements

The event stream must support:
- event-by-event playback
- timeline scrubbing
- node state reconstruction
- route decision inspection
- command/output inspection
- review action inspection

If replay cannot explain a run from stored events, the schema is incomplete.

### 6.1 UI inspection support

The Replay View's `EventInspector` component renders typed panes for the following event families, pulling structured fields from the payload:

| Family | Pane | Payload fields rendered |
|--------|------|------------------------|
| `node.*` | NODE CONTEXT | `node_type`, `attempt`, `workspace_root`, `input_refs[]`, `output`, `error` |
| `router.*` / `edge.*` | ROUTING DECISION | `router_node_id`, `reason`, `selected_edge_ids[]` |
| `command.*` | COMMAND | `command`, `shell`, `cwd`, `exit_code`, `duration_ms`, `stdout_bytes`, `stderr_bytes`, `timeout_ms` |

All events additionally show the envelope fields and full JSON payload. New event families (agent, memory, review, guardrail) can be added by creating a new pane component in `EventInspector.tsx`.

---

## 7. Versioned assistant report contract (EVENT-900, DEC-018)

Implemented types: `crates/event-model/src/report.rs` and
`crates/event-model/src/worker_summary.rs`. Wire schemas (JSON Schema draft-07):
`schemas/assistant-report.v1.schema.json`, `schemas/worker-summary.v1.schema.json`,
`schemas/control-request.v1.schema.json`. Valid and invalid examples live in
`schemas/examples/<schema>/`; Rust tests and `schemas/validate-examples.sh` both
check that every `valid-*` file is accepted and every `invalid-*` file rejected.

### 7.1 Report envelope

```json
{
  "schema_version": 1,
  "report_id": "codex:sess-22:hook:post_tool_use:0042",
  "source": "hook",
  "mode": "real",
  "owner": { "harness": "codex", "session_id": "sess-22" },
  "run_id": "6f1c2f0e-8a5b-4c1e-9d2a-0b3c4d5e6f70",
  "workflow_id": "1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d",
  "workflow_revision": 3,
  "produced_at": "2026-12-04T21:05:12.345Z",
  "body": { "kind": "activity", "event_type": "command.completed",
            "payload": { "command": "cargo test", "exit_code": 0, "stdout": "[redacted]" } },
  "evidence": [{ "kind": "hook_payload", "locator": "hook:post_tool_use:0042" }],
  "redactions": [{ "field_path": "/body/payload/stdout", "reason": "secret_pattern",
                   "rule_id": "builtin.github_token", "removed_bytes": 40 }],
  "coverage": [{ "capability": "subagent_lifecycle", "status": "missing",
                 "reason": "harness exposes no subagent hook" }]
}
```

| Field | Meaning |
|---|---|
| `schema_version` | Envelope version; only `1` is accepted. Unknown versions are rejected, never guessed. |
| `report_id` | Producer-assigned idempotency key (≤200 chars), unique per project database. |
| `source` | Exactly one tier: `hook`, `transcript`, `artifact`, `assistant_report`. `assistant_report` is an assertion and is never presented as captured evidence (`SourceTier::is_captured_evidence`). |
| `mode` | `real` or `simulation`. Replay is **not** a stored mode (see 7.4). |
| `owner` | Owning assistant session: `harness` (`claude_code`/`codex`), `session_id`, optional `harness_version`, `worker_session_id`. |
| `workflow_id`, `workflow_revision` | Pinned workflow definition revision. |
| `task_cycle` | Optional ralphloop cycle: `cycle_id`, 1-based `iteration`, `task_id`, `worktree.{base_commit, branch, path?}`. Distinct from node retry attempts. |
| `produced_at` | Producer clock, informational. Replay order is the recorder-assigned per-run `sequence`. |
| `causation_id`, `correlation_id` | Optional, as in the legacy envelope. |
| `body` | Tagged by `kind`: `activity` (existing event-type vocabulary + payload), `worker_summary`, `control`, `contact_lost`, `coverage`. |
| `evidence` | References (`file`, `diff`, `check_output`, `transcript_span`, `hook_payload`) with `locator` and optional `sha256`. |
| `redactions` | Typed gaps: JSON-pointer `field_path`, `reason` (`secret_pattern`, `user_pattern`, `path_glob`, `environment_value`), optional `rule_id`/`removed_bytes`. Never contains the removed text or pattern. |
| `coverage` | Per-capability capture status (`captured`, `partial`, `missing`, `unknown`), separate from execution status. Each capability at most once. |

Cross-field rules enforced by `ReportEnvelope::validate` (all but the last two are
also expressed in the JSON Schema):

- `mode: simulation` requires `source: assistant_report` and no `evidence`;
  simulation never implies edits, checks or approvals.
- `worker_summary` bodies require `source: assistant_report` and a `task_cycle`;
  the summary's `task_id`, `base_commit` and `branch` must equal the cycle's.
- `control` with phase `delivered` must come from a `hook`; `outcome` is required
  for, and only allowed with, phase `outcome_observed`.
- Rust only: summary/cycle equality and unique coverage capabilities.

### 7.2 Identity, duplicates and ordering

Report identity is `report_id`. `ReportEnvelope::classify_duplicate` compares an
incoming report with the stored report of the same id by canonical JSON value:

- no stored report → `New` (validate, then append with the next per-run sequence);
- identical content → `Duplicate` (acknowledge the retry; append nothing);
- different content → `Conflict` (reject; append nothing).

Migration `002_assistant_reports.sql` adds the `reports` table (primary key
`report_id`, `UNIQUE(run_id, sequence)`, CHECK constraints for tier, mode and
simulation-only-assertions) and the `control_requests` table.

Redaction (FOUND-903, DEC-020) happens inside `append_report` before validation:
the stored envelope is the redacted one, with recorder-added `redactions` gaps
appended after any producer-supplied gaps. Identity comparison uses the redacted
form, so an identical retry under the same capture policy is still a `Duplicate`;
a retry after the policy changed may be classified as a `Conflict`. Migration
`003_retention_prunes.sql` adds `retention_prunes` and `pruned_runs` (additive;
existing rows unchanged). No wire schema change: gaps use the EVENT-900
`RedactionGap` shape and disabled transcript capture is reported through the
existing `transcript` coverage record (`partial`).

`Recorder::append_report` (FOUND-900, DEC-019) validates, then classifies and
allocates `MAX(sequence)+1` for the run inside one IMMEDIATE transaction on a WAL
database with a busy timeout. It returns `Appended { sequence }` or
`Duplicate { sequence }`; invalid or conflicting reports write nothing. Sequences
are gapless from 1 per run under concurrent writer processes. The merged view
(`run_records`) lists legacy events first (provenance `legacy`), then reports,
resumable from a `RecordCursor { legacy, report }`.

### 7.3 Control requests

A `ControlRequest` (`schemas/control-request.v1.schema.json`) is created by a client
(`origin`: `cli`, `mcp`, `desktop`, `terminal`) for an owner session with an
`action` (`approve`, `reject`, `cancel`, `pause`, `resume`), `actor`, optional
`target_revision` and `reason`. It is a request, not evidence, so it has an origin
rather than a source tier. Its progress is reported through `control` bodies
correlated by `request_id`:

`requested` (the request row) → `delivered` (hook) → `acknowledged` | `declined`
→ `outcome_observed` (`applied`, `not_applied`, `unknown`).

Acknowledgment is not proof of effect; an unanswered request stays pending.

### 7.4 Real, simulation and replay

- `real`: activity of an assistant-owned run against a real workspace.
- `simulation`: mock-driver output, stored as assertions only. Workflow
  simulations use the engine event types as `activity` bodies; mocked task loops
  use `simulation.loop.started` (`max_tasks`, `max_iterations`),
  `simulation.task_cycle.started` (`iteration`, `task_id`),
  `simulation.task_cycle.finished` (`iteration`, `task_id`, `outcome`) and
  `simulation.loop.stopped` (`iterations`, `tasks_done`, `stop`) without a
  `task_cycle` reference (DEC-022). Example:
  `{"event_type":"simulation.task_cycle.finished","payload":{"iteration":2,"task_id":"B","outcome":"no_progress"}}`.
- Replay is `ViewMode::Replay`, a read-only projection over stored records; it is
  never written to a record. `ViewMode::Live` follows new appends.

### 7.5 Lost contact

`contact_lost` (`last_contact_at`, `detail`) records loss of contact with the
owner. It is coverage information and never a run/node lifecycle transition;
the last accepted lifecycle state stays as reported.

### 7.6 Worker summary v1

```json
{
  "schema_version": 1,
  "task_id": "EVENT-900",
  "status": "success",
  "checks": [{ "command": "cargo test --workspace --exclude agent-arcade", "outcome": "passed" }],
  "docs": { "status": "updated" },
  "files_changed": ["crates/event-model/src/report.rs"],
  "base_commit": "89d4799",
  "branch": "ralph/cycle-3-event-900",
  "head_commit": "0a1b2c3d4e5f60718293a4b5c6d7e8f901234567"
}
```

`task_id` is required but `null` when no task was startable. `status` is
`success`, `failure` or `blocked`; check outcomes are `passed`, `failed`,
`skipped`, `not_run`; docs status is `updated`, `not_applicable`, `missing`.
`success` requires a task id, no failed check, docs not `missing` and no
`failure_reason`; `failure`/`blocked` require a non-empty `failure_reason`.
Commits are 7–64 lowercase hex characters. Unknown fields are rejected. Use the
schema with `claude -p --json-schema` / `codex exec --output-schema`.

### 7.7 Legacy compatibility and migration

- The `events` table and `RunEvent` envelope are unchanged; migration 002 is additive.
- Legacy rows get no source tier, owner, mode or coverage; projections label them
  `Provenance::Legacy` (`{"provenance":"legacy"}`) instead of inventing provenance.
- Existing databases upgrade in place (tested from a v1-only database).
- A future envelope version adds a new schema file and `schema_version`; v1 records
  remain readable and are never rewritten.

