# Architecture

## Accepted target: assistant-owned execution (DEC-014, 2026-10-27)

PigeonCoop is a skill + CLI + MCP toolset backed by Rust recording, validation,
persistence, replay, and mock simulation. Desktop and terminal workspaces are
optional clients. Native Windows and Linux are both required v1 execution targets.
This target supersedes the desktop-owned execution topology below; that topology
and its implementation notes remain as migration context, not the new contract.

```text
User <-> Existing assistant session + PigeonCoop skill
                    | owns real work: plans, board edits, bounded task workers
                    | reports activity/evidence; consumes control requests
                CLI / MCP
                    |
       Shared Rust recording/application boundary
       validation + durable event log + project/evidence queries
                    |
           SQLite + referenced artifacts
                    |
       optional desktop / optional terminal workspace

       Mock-only Rust driver -> isolated simulation records
```

### Responsibilities and truth

- The assistant session owns real dispatch, worker/process lifetime, deterministic
  routing decisions, retries, task bounds, permissions, and outcome reporting.
- Rust validates submitted reports and maintains the authoritative *recorded
  projection*. A valid report is not independent proof of its content.
- Clients render accepted records plus explicit capture/source/coverage metadata.
  They never infer execution truth from terminal text, timers, or silence.
- Real runs identify an owner and workflow revision. Viewers and the recorder
  cannot silently adopt a run or continue real work after its owner exits.
- Human review/cancellation actions are correlated requests to the owner, with
  separate acknowledgment and observed-outcome reporting. Missing owners leave
  requests pending/unavailable; Rust does not launch substitute agents.
- Rust may execute mock transitions in simulation, with no real executor path.

The full target contract is [INTEGRATION_CONTRACT.md](INTEGRATION_CONTRACT.md).
Exact wire fields and new event payloads require a versioned implementation
contract; no JSON schema, SQL migration, or lifecycle enum changes here.

### Shared application boundary and delivery

Extract domain services from Tauri command handlers and TauriEventLog rather than
copying them into independent CLI/MCP runtimes. Acknowledged reports are durable,
delivery retries are idempotent, and stable per-run append order drives replay.
Reconnect backfills then follows from a durable position. Multi-process clients
coordinate through SQLite itself (DEC-017): each process opens the project
database in WAL mode with a busy timeout, and report-identity uniqueness plus
per-run sequence allocation happen inside the append transaction. No recorder
daemon is required in v1, and none would gain orchestration authority.
Implemented (FOUND-900, DEC-019): `persistence::recording::Recorder` provides the
append, merged legacy/report record view, task-cycle query and read-time run
inspection (coverage, lost contact, pending requests). It has no dispatch path;
the legacy desktop executor keeps writing `events` through `EventRepository`.

Capture is hook-first: Claude Code and Codex hooks and session transcripts feed
the recorder, with assistant reports stored as a separate assertion tier. Pending
control requests reach the owner through the same hooks. Content is redacted
before persistence and each redaction is recorded as a gap. Implemented
(FOUND-903, DEC-020): `Recorder::append_report` runs `persistence::redaction`
with the project capture policy before validation, so the redaction stage is
inside the shared append path rather than in each transport; exports re-apply it
and retention prune is an explicit, recorded operation.

Keep provenance and recording coverage distinct from RunStatus/NodeStatus.
Lost contact cannot fabricate a terminal status. Legacy traces retain their
existing semantics and unspecified provenance; migration must not invent events.

### General workflows and the first template

Keep WorkflowDefinition separate from RunInstance, RunEvent, MemoryState, and
NodeSnapshot. Reuse typed node vocabulary, validators, reducers, and state
machines. Do not invoke the old real-work scheduler as a second owner of an
assistant-owned run. Keep the legacy execution path isolated during migration.

The first built-in template is project-plan -> edit-workboard ->
ralphloop(start-task, explicit tasks/iterations bound). One fresh worker handles
at most one dependency-ready task per cycle. The assistant halts on the bound,
failure, blocking, invalid/missing JSON summaries, or no task progress. Each
cycle runs in its own git worktree/branch from a recorded base commit, and its
branch diff is the cycle's file-change evidence (DEC-017). Cycle/task
identity is distinct from node retry attempts. These outer task cycles do not
require graph back-edges; the existing individual graph remains a DAG (DEC-002).

Project inspection links document/plan revisions, board snapshots/dependencies,
task cycles, runs, artifact references, file-change evidence, and check results.
The skill owns board edits; Rust indexes evidence without becoming a second board
writer. Missing captures and ambiguous change attribution remain visible.

### Optional viewers and mock simulation

Desktop uses Tauri + React/TypeScript. The terminal workspace uses Rust with a
toolkit chosen during implementation. Both consume the same stored project/run
data and request actions through the common boundary. DEC-015 calls for a fresh
pixel-character desktop workspace and terminal cell/ASCII equivalents, retiring
current RPG and older city/pigeon art. Characters/stations present recorded
session/task context, not new node types or execution logic. Graph editing is
secondary; a permanent canvas is not required.

A separate Rust visual runtime is planned for actor positions/facing, approach/
interaction sequences and sprite-sheet clip/frame sampling. It consumes recorded
projections and owns presentation only; it never dispatches agents or changes
RunStatus/NodeStatus. Default edges become an agent visiting another and playing
an interaction, with stations as optional context. Stable scene layout and clip
metadata support replay reconstruction and reduced-motion fallback.

UI-RUN-902 prototypes that boundary in the renderer lab (DEC-025). Rust projects
the synthetic observations at a requested replay time and returns recorded
status, contact and report alongside the visual phase and each actor's frame
rectangle, ground position, foot anchor and facing. The same sampler compiles
to WASM for in-process webview sampling. Pixi Canvas draws those frames,
Macroquad can consume the same rectangles, and the native fixture demonstrates
a terminal cell/text projection. The browser path fits the existing Tauri shell
without per-frame IPC. A native drawing surface inside the shell would require
separate integration and platform checks. Playback never delays actual workflow
events.

Simulation uses explicit mock outcomes for routes, reviews, retries, and limits.
It may write isolated application-owned simulation data, but cannot invoke real
agents, shells, network tools, or write to the selected repository. Replay only
reads recorded history. Modes must be explicit and separate in storage and UI.
Implemented (ENGINE-900, DEC-022): `crates/simulation` drives scripted outcomes
through the engine validator, coordinator, review handling and `apply_routing`
with deterministic serial scheduling, mocks bounded task loops, and stores
traces as `mode: simulation` reports in a database marked as a simulation store
via the shared `Recorder`. It has no executor, process, network or file access.

### Platforms, packaging, and migration

The headless skill/CLI/MCP path cannot depend on Tauri, WebKit, or a display.
Verify native Windows and Linux shell selection/quoting, argv, filesystem paths,
PTY support, process trees/cancellation, and evidence capture. Current sh -c
adapters are migration work, not portable execution support. Windows-to-WSL
execution is deferred; macOS support is not a v1 release gate. Native Windows
verification runs on a separate Windows machine (DEC-017).

Existing crates and binary names remain until the packaging step renames them
to `pigeoncoop` (DEC-017). Target delivery starts with recording
contracts and schema migration, shared domain services, then CLI/skill and MCP
integration, native OS verification, mock simulation and optional viewers. Reuse
the current core; do not rewrite the renderer in Rust as part of this shift.

## Existing desktop baseline — migration reference

The numbered sections below describe the pre-DEC-014 design/implementation.
Desktop-owned orchestration, mandatory builder/UI layout, and future-only CLI or
simulation language are superseded by the target above. Current APIs remain
supported until explicit migration; their presence does not make them suitable
for assistant-owned runs.

## 1. System overview

Agent Arcade is a local-first desktop system with four major layers:

1. **Desktop shell** — Tauri packaging and native bridge
2. **Frontend UI** — React/TypeScript app for building, monitoring, and replaying workflows
3. **Core engine** — Rust workflow execution engine and event/state system
4. **Persistence** — SQLite-backed storage for workflows, runs, and events

The architecture is intentionally optimized for:
- deterministic execution state
- replayability
- practical local task execution
- clear separation between workflow definition and run state

---

## 2. Top-level component model

```text
+----------------------------------------------------------+
|                     Tauri Desktop App                    |
|                                                          |
|  +-------------------+        +-----------------------+  |
|  | React/TS UI       | <----> | Tauri Bridge         |  |
|  | - Sidebar (lib)   |        | commands / events    |  |
|  | - Design surface  |        +----------+------------+  |
|  | - Run surface     |                   |               |
|  |   (live + replay) |                   v               |
|  +-------------------+        +-----------------------+  |
|                               | Rust Core Engine      |  |
|                               | - workflow validator  |  |
|                               | - run coordinator     |  |
|                               | - state machines      |  |
|                               | - event bus           |  |
|                               | - runtime adapters    |  |
|                               +----------+------------+  |
|                                          |               |
|                                          v               |
|                               +-----------------------+  |
|                               | SQLite Persistence    |  |
|                               | - workflows           |  |
|                               | - versions            |  |
|                               | - runs                |  |
|                               | - events              |  |
|                               | - settings            |  |
|                               +-----------------------+  |
+----------------------------------------------------------+
```

---

## 3. Architectural style

### 3.1 Event-sourced execution core
The engine should emit typed events for every important transition. Run replay is reconstructed from an event stream plus stored snapshots or derived state.

### 3.2 State-machine-driven lifecycle
Runs and nodes are modeled as explicit state machines. The UI reflects state from the engine rather than deriving it independently.

### 3.3 Local-first command execution
Execution targets in v1 are primarily local CLI/shell-backed actions running in a selected workspace or repository root.

### 3.4 Constrained workflow graph
Workflow execution is graph-based but intentionally constrained to preserve observability and debuggability.

---

## 4. Primary runtime responsibilities

### Frontend responsibilities
- graph editing
- node configuration
- run view rendering
- replay timeline UI
- validation feedback display
- settings/workspace selection

### Core engine responsibilities
- validate workflow definitions
- construct run plans
- schedule node execution
- manage run and node state transitions
- emit typed events
- enforce guardrails and limits
- invoke runtime adapters
- persist run/event data

### Persistence responsibilities
- store workflow definitions and versions
- store run metadata
- store append-only event history
- support lookup for replay and library views

---

## 5. Domain model

### 5.1 WorkflowDefinition
Static graph definition editable by the user.

Suggested fields:
- `workflow_id`
- `name`
- `version`
- `metadata`
- `nodes[]`
- `edges[]`
- `default_constraints`
- `created_at`
- `updated_at`

### 5.2 NodeDefinition
Static description of one node.

Fields:
- `node_id`
- `node_type`
- `label`
- `config` — typed `NodeConfig` enum; discriminated by `node_type` during JSON deserialisation
- `input_contract`
- `output_contract`
- `memory_access`
- `retry_policy`
- `display`

#### NodeConfig variants (`crates/workflow-model/src/node_config.rs`)

| NodeKind     | Config struct            | Required fields          | Optional fields                     |
|--------------|--------------------------|--------------------------|-------------------------------------|
| `start`      | `StartNodeConfig`        | —                        | —                                   |
| `end`        | `EndNodeConfig`          | —                        | —                                   |
| `agent`      | `AgentNodeConfig`        | `prompt`                 | `command`, `provider_hint`, `model`, `output_mode` |
| `tool`       | `ToolNodeConfig`         | `command`                | `shell`, `timeout_ms`               |
| `router`     | `RouterNodeConfig`       | `rules[]`                | —                                   |
| `memory`     | `MemoryNodeConfig`       | `key`, `scope`, `operation` | —                                |
| `human_review` | `HumanReviewNodeConfig` | —                       | `prompt`, `reason`, `available_actions` |

`NodeConfig` serialises as the inner struct (untagged). `node_type` drives deserialisation so no extra discriminator field is needed in JSON.

### 5.3 EdgeDefinition
Static directed connection between nodes.

Suggested fields:
- `edge_id`
- `source_node_id`
- `target_node_id`
- `condition_kind`
- `condition_payload`
- `label`

### 5.4 RunInstance
One execution of a workflow definition.

Suggested fields:
- `run_id`
- `workflow_id`
- `workflow_version`
- `status`
- `workspace_root`
- `created_at`
- `started_at`
- `ended_at`
- `active_nodes[]`
- `constraints`
- `summary`

### 5.5 RunEvent
Immutable event emitted during execution.

Suggested fields:
- `event_id`
- `run_id`
- `workflow_id`
- `node_id?`
- `event_type`
- `timestamp`
- `payload`
- `causation_id?`
- `correlation_id?`

### 5.6 MemoryState
Execution-visible memory scoped to run or node.

Suggested scopes:
- `run_shared`
- `node_local`

---

## 6. Node taxonomy

### Start Node
No inbound edges. Initializes execution.

### End Node
Terminal node for success/failure completion.

### Agent Node
Represents an agent task. In v1 this is typically executed via a CLI/provider adapter and produces a structured output artifact plus logs.

### Tool Node
Represents a tool/script/build/test/lint/action against the workspace.

### Router Node
Evaluates deterministic routing conditions and activates one or more outgoing edges.

### Memory Node
Reads from or writes to run-scoped or node-local memory.

### Human Review Node
Suspends execution and waits for operator intervention.

---

## 7. Execution model

### 7.1 Workflow execution style
Primary model:
- directed graph execution
- single local coordinator
- deterministic routing rules
- bounded retries
- optional pause/resume

### 7.2 Run lifecycle
Implemented as `RunStatus` in `crates/workflow-model/src/run.rs`. Variants:
- `Created`
- `Validating`
- `Ready`
- `Running`
- `Paused`
- `Succeeded`
- `Failed`
- `Cancelled`

State transitions are enforced by `crates/core-engine/src/state_machine/mod.rs` via `try_transition(current: &RunStatus, input: RunTransitionInput) -> Result<(RunStatus, RunEventKind), TransitionError>`. Valid transitions:
- `Created` → `Validating` (BeginValidation → emits `run.validation_started`)
- `Validating` → `Ready` (ValidationPassed → emits `run.validation_passed`)
- `Validating` → `Failed` (ValidationFailed → emits `run.validation_failed`)
- `Ready` → `Running` (Start → emits `run.started`)
- `Running` → `Paused` (Pause → emits `run.paused`)
- `Paused` → `Running` (Resume → emits `run.resumed`)
- `Running` → `Succeeded` (Succeed → emits `run.succeeded`)
- `Running` → `Failed` (Fail → emits `run.failed`)
- `Running` → `Cancelled` (Cancel → emits `run.cancelled`)
- `Paused` → `Cancelled` (Cancel → emits `run.cancelled`)

All other transitions return `TransitionError::InvalidTransition`. The function is pure (no I/O or side effects).

### 7.3 Node lifecycle
Implemented as `NodeStatus` in `crates/workflow-model/src/run.rs`. Variants:
- `Draft`
- `Validated`
- `Ready`
- `Queued`
- `Running`
- `Waiting`
- `Succeeded`
- `Failed`
- `Cancelled`
- `Skipped`

Per-node state is captured in `NodeSnapshot` (same file): `node_id`, `status`, `attempt`, `started_at`, `ended_at`, `output`.

Node state transitions are enforced by `crates/core-engine/src/state_machine/node.rs` via `try_node_transition(current: &NodeStatus, attempt: u32, input: NodeTransitionInput) -> Result<(NodeStatus, u32, NodeEventKind), NodeTransitionError>`. The returned `u32` is the new attempt count (incremented only on `ScheduleRetry`). Valid transitions:
- `Ready` → `Queued` (Queue → emits `node.queued`)
- `Queued` → `Running` (Start → emits `node.started`)
- `Running` → `Waiting` (WaitForReview → emits `node.waiting`)
- `Waiting` → `Running` (Resume → emits `node.started`)
- `Running` → `Succeeded` (Succeed → emits `node.succeeded`)
- `Running` → `Failed` (Fail → emits `node.failed`)
- `Failed` → `Queued` (ScheduleRetry → emits `node.retry_scheduled`, increments attempt)
- `Running` → `Cancelled` (Cancel → emits `node.cancelled`)
- `Queued` → `Cancelled` (Cancel → emits `node.cancelled`)
- `Waiting` → `Cancelled` (Cancel → emits `node.cancelled`)
- `Ready` → `Skipped` (Skip → emits `node.skipped`)
- `Queued` → `Skipped` (Skip → emits `node.skipped`)

All other transitions return `NodeTransitionError::InvalidTransition`. The function is pure (no I/O or side effects).

### 7.4 Guardrails
At minimum support:
- `max_retries`
- `max_runtime_ms`
- `max_steps`
- optional budget/token controls where available

---

## 8. Runtime adapter model

The first execution target is a CLI wrapper model.

### v1 adapter types
- shell command adapter
- external CLI agent adapter
- local tool/script adapter

### Adapter requirements
Each adapter should expose a consistent interface such as:
- prepare execution
- launch process
- stream stdout/stderr/progress
- capture exit code
- collect outputs/artifacts metadata
- emit completion/failure events

### Implementation notes (ADAPT-001)
- `Adapter` trait defined in `crates/runtime-adapters/src/lib.rs`
- Methods: `prepare`, `execute`, `abort` — all return `Pin<Box<dyn Future + Send>>` for object-safety
- `execute` receives `&NodeDefinition`, `workspace_root: &str`, `&MemoryState`, and `mpsc::Sender<CommandEventKind>` for streaming events
- Returns `AdapterOutput` (output JSON, exit_code, stdout, stderr, duration_ms) or `AdapterError`
- `MockAdapter` in `crates/runtime-adapters/src/mock/mod.rs` — configurable canned output for engine tests

### Implementation notes (ADAPT-002)
- `CliAdapter` in `crates/runtime-adapters/src/cli/mod.rs`
- Executes commands via `sh -c <command>` in the given `workspace_root`
- Command extracted from `node.config` by matching on `NodeConfig::Tool(cfg)` and reading `cfg.command` — **do not call `.get("command")` on `NodeConfig`; it is a typed enum, not a `serde_json::Value`**
- Streams stdout/stderr via background `tokio::spawn` tasks, emitting `CommandEventKind::Stdout/Stderr` chunks
- Abort support: `CliAdapter` stores a `oneshot::Sender`; `abort()` sends the signal; `execute` races via `tokio::select!`
- Timeout from `node.retry_policy.max_runtime_ms`; emits `CommandEventKind::Failed` with reason on timeout or abort
- Event sequence: `Prepared` → `Started` → `Stdout`/`Stderr` (streamed) → `Completed` or `Failed`
- All metadata fields logged: command, shell, cwd, timeout_ms, exit_code, duration_ms, stdout_bytes, stderr_bytes

### Implementation notes (ADAPT-003)
- `AgentCliAdapter` in `crates/runtime-adapters/src/agent.rs`
- Wraps external agent CLIs (e.g. `claude-code`, `aider`) as Agent node executors
- Does not implement the `Adapter` trait (which uses `CommandEventKind`); instead exposes its own `prepare`/`execute`/`abort` methods with `mpsc::Sender<AgentEventKind>`
- Command resolution: `AgentNodeConfig.command` > `AgentNodeConfig.provider_hint` > error
- Model selection: `AgentNodeConfig.model` carries the specific model identifier (e.g. `"claude-sonnet-4-6"`) to pass to the provider adapter; absent means use adapter default. Distinct from `provider_hint`: `provider_hint` selects which adapter handles the node; `model` selects which model that adapter requests.
- Prompt is piped to stdin of the spawned process; stdout is streamed as `AgentEventKind::OutputReceived` events
- `AgentOutputMode` (DEC-005): `Raw` (default, `{"raw": "<stdout>"}`), `JsonStdout` (parse all stdout as JSON), `JsonLastLine` (parse last non-empty line as JSON)
- Event sequence: `RequestPrepared` → `Started` → `OutputReceived`* → `Completed` or `Failed`
- Non-zero exit code emits `AgentEventKind::Failed` with the exit code in `error_code`
- Abort/timeout support identical to `CliAdapter` pattern (oneshot channel + `tokio::select!`)

### Implementation notes (ADAPT-005)
- `PROVIDER_REGISTRY` — a private `&[(&str, &str, &str)]` constant in `crates/runtime-adapters/src/agent.rs` mapping known `provider_hint` keys to `(base_command, model_flag)`: `"claude"` → (`"claude"`, `"--model"`), `"openai"` → (`"codex"`, `"--model"`). Gemini was removed per DEC-010. Per DEC-006, this registry is adapter-layer static data, not part of the serialized schema.
- `resolve_command()` priority, updated: (1) `config.command` verbatim, always wins; (2) `config.provider_hint` matched against `PROVIDER_REGISTRY` — if `config.model` is set, the resolved command is `"<base_command> <model_flag> '<model>'"` (model value single-quote shell-escaped via a local `shell_quote` helper), otherwise just `<base_command>`; (3) unknown `provider_hint` falls back to using it as the raw command verbatim (pre-existing behaviour, model is ignored in this fallback since there is no known model flag to attach it to).
- `provider()` — event metadata string, updated: returns `"<provider_hint>/<model>"` when both are set, `"<provider_hint>"` when only the hint is set, else falls back to `config.command`, else `"unknown"`. Enriches `AgentRequestPreparedPayload.provider` and `AgentStartedPayload.provider`.
- TypeScript mirror of the registry belongs in `apps/desktop/src/types/providers.ts` (not yet created as of ADAPT-005; tracked by UI-BLD-008) — the Rust and TS tables must be kept in sync when a provider is added.

### Implementation notes (interactive claude sessions — DEC-009)
- Agent nodes with `provider_hint: "claude"` and no explicit `command` take the **interactive PTY path**; all other agent nodes keep the pipe path above.
- The adapter spawns `claude --session-id <uuid> [--model <alias>] --permission-mode <mode> --settings <hook-json> <prompt>` inside a `portable-pty` pseudo-terminal (argv array, no `sh -c`), cwd = workspace root.
- A `Stop` hook injected via `--settings` writes its stdin JSON (which includes `last_assistant_message` and `transcript_path`) to a per-session sentinel file; the adapter polls for it to detect turn completion.
- Final output = the sentinel's `last_assistant_message` (primary), else the last `assistant` entry's text blocks from the transcript JSONL at `transcript_path` read at turn end while the session is live (the CLI rotates transcript files on exit). `AgentOutputMode` applies to that text (DEC-005 as amended by DEC-009).
- Raw PTY bytes flow through a dedicated `TerminalIo` channel set (output bytes out, keystrokes in, resize) that the Tauri layer bridges to `agent_terminal_output` window events and `agent_terminal_input`/`agent_terminal_resize` commands. Terminal bytes never enter the run event log.
- Two-phase API so the Tauri dispatcher controls state between turn-end and node completion: `start_interactive()` (spawn → prompt → first Stop sentinel) and `finalize_interactive()` (send `/exit`, await exit, parse transcript, emit `Completed`). `completion_mode: auto` finalizes immediately; `manual` transitions the node Running → Waiting and finalizes only when the `complete_agent_node` command fires.
- Timeout (`retry_policy.max_runtime_ms`) bounds the first turn; abort kills the PTY child. A missing sentinel at timeout fails the node with an explicit reason — the adapter never silently falls back to headless mode.

### Execution assumptions approved for v1
- commands execute within a chosen workspace root
- arbitrary shell commands are allowed
- raw write commands are allowed
- structured patch-aware editing flows are preferred where possible
- all side effects must be observable through logs/events/metadata as much as practical

---

## 9. Event flow

Representative execution flow:

1. user starts run
2. engine validates workflow
3. engine emits `run.started`
4. start node activates downstream node(s)
5. engine emits `node.queued`
6. node executes via adapter
7. adapter emits progress-related events
8. engine applies result and determines routing
9. engine emits `edge.routed`
10. next node(s) activate
11. run continues until terminal condition
12. engine emits `run.succeeded`, `run.failed`, or `run.cancelled`

This flow must be reconstructable from persisted events.

---

## 10. UI architecture

**Unified workspace (DEC-011).** The frontend is a single screen, not four
routed views. `App.tsx` composes three regions:

- **Workflow sidebar** (`components/sidebar/WorkflowSidebar.tsx`) — the
  always-visible library: workflow list (new/import/export) with the selected
  workflow expanded to show its run history.
- **Top bar** — workflow name (editable), Save (Ctrl+S), Validate, the
  persisted workspace-root input, and a one-click **Run** button
  (save → `create_run` → `start_run` → open run surface).
- **Stage** — shows exactly one of:
  - `views/DesignSurface.tsx` (edit mode) when a workflow is selected, or
  - `views/RunPanel.tsx` (run surface) when a run is selected.

Selecting a workflow in the sidebar loads it onto the canvas; selecting a run
overlays the run surface; "Edit workflow" returns to the canvas. The former
Builder / Live Run / Replay / Library views map onto these surfaces as
described below.

### 10.1 Design surface (formerly Builder View)
Purpose:
- author workflows
- configure nodes/edges
- validate graph

Key panels:
- canvas
- node palette
- property inspector
- validation/errors overlay (floats over the canvas)

Implementation notes:
- `views/DesignSurface.tsx` exposes a `buildWorkflow(id, name)` imperative
  handle; the App top bar owns Save/Validate and pulls flow data through it.
- `flowToWorkflow()` (exported from the same module) converts React Flow
  state to a `WorkflowDefinition`.

### 10.2 Run surface (formerly Live Run View + Replay View)
Purpose:
- monitor active execution and inspect completed runs — one surface

Key panels:
- read-only graph with event-derived node state overlays (same canvas
  geometry the workflow was designed on)
- run strip: status, workflow name, run id, workspace, elapsed, start/cancel
- timeline dock: scrubber + LIVE badge, event feed, detail tabs
  (EVENT → `EventInspector`, OUTPUT → `CommandOutputPanel`)
- embedded agent session terminal (DEC-009) docked under the graph

Implementation notes:
- `apps/desktop/src/views/RunPanel.tsx`; accepts `runId: string` plus an
  `onRunStatusChange` callback so the sidebar run chips stay in sync
- On mount/runId change: `ipc.getRun()`, `ipc.getWorkflow()`, then
  **backfills the persisted event log** via `ipc.listEventsForRun()` so runs
  opened mid-flight (or after completion) show full history
- Subscribes via `listen()` to `run_status_changed`, `run_event_appended`,
  `human_review_requested`; streamed events are deduped against the backfill
  by `event_id`; a 2s polling fallback covers unreliable event delivery
- **Live and replay are the same derivation**: node states come from
  `deriveNodeStates(events, index)` and token usage from
  `deriveTokenPcts(events, index)` (`src/state/`); following the live tail
  means `index = events.length - 1`, scrubbing just picks an earlier index
- Scrub state: `null` = follow tail (auto-scroll feed, LIVE badge on active
  runs); a number = rewound (jump-to-latest button appears)
- `toVisualState()` maps backend `NodeStatus` to the 8 visual states; all 8
  have distinct CSS styles in `global.css`; active edges animate
- Listeners filter by `runId`; all `UnlistenFn` handles released on unmount

### 10.3 Workflow sidebar (formerly Library View)
Purpose:
- manage workflows and run history; the only navigation surface

Key panels:
- workflow list with new/import/export
- run history under the selected workflow (status chips, click to open)

---

## 11. Persistence architecture

SQLite is the primary local datastore.

### Suggested stored entities
- `workflows`
- `workflow_versions`
- `runs`
- `events`
- `settings`
- optional `artifacts`

### Storage guidance
- use normalized tables for core metadata
- store config and payloads as JSON blobs where useful
- preserve append-oriented event history
- support efficient lookup by run id and workflow id

### Implementation notes (PERSIST-001)
- Driver: `rusqlite` (bundled, no system SQLite required)
- Connection wrapper: `Db` in `crates/persistence/src/sqlite/mod.rs`
- Entry points: `Db::open(path)` for file databases, `Db::open_in_memory()` for tests
- Migrations: versioned SQL files in `crates/persistence/migrations/`, embedded via `include_str!`
- Migration tracking: `migrations` table records applied version + timestamp; re-running is safe (idempotent)
- Tables created on first launch: `migrations`, `workflows`, `workflow_versions`, `runs`, `events`, `settings`, `artifacts`

### Implementation notes (PERSIST-002)
- Workflow repository: `crates/persistence/src/repositories/workflows.rs`
- Functions: `save_workflow`, `get_workflow_by_id`, `list_workflows`, `save_workflow_version`, `get_workflow_version`
- `save_workflow` upserts the `workflows` metadata row and inserts/replaces a `workflow_versions` row
- `get_workflow_by_id` returns the highest-version snapshot for a given workflow UUID
- `list_workflows` returns the latest version of each distinct workflow, ordered by `created_at DESC`
- `save_workflow_version` inserts a versioned snapshot independently (used when bumping version without changing the `workflows` row)
- `get_workflow_version` retrieves an exact `(workflow_id, version)` pair
- `WorkflowDefinition` is serialized as JSON into the `definition_json` blob column
- Error type: `RepoError` (wraps `rusqlite::Error` and `serde_json::Error`)

### Implementation notes (PERSIST-003)
- Run repository: `crates/persistence/src/repositories/runs.rs`
- Exposed as `RunRepository<'db>` — a struct holding `&Db`
- `create_run(run)`: inserts a new `RunInstance` row into `runs`
- `update_run_status(run_id, status, started_at, ended_at)`: updates status and timestamps in-place
- `get_run_by_id(run_id)`: single run lookup by UUID; returns `None` if not found
- `list_runs_for_workflow(workflow_id)`: all runs for a workflow, ordered by `created_at DESC`
- `get_active_runs()`: all runs with status in `{created, validating, ready, running, paused}`
- `active_nodes` and `constraints` are not persisted in schema v1; on load, `active_nodes` defaults to `[]` and `constraints` to `RunConstraints::default()`
- Error type: `RunRepoError` (wraps `rusqlite::Error`, parse errors, and invalid status strings)

### Implementation notes (PERSIST-004)
- Event log repository: `crates/persistence/src/repositories/events.rs`
- Exposed as `EventRepository<'db>` — a struct holding `&Db`
- `append_event`: insert-only, assigns monotonically increasing `sequence` per `run_id`
- `list_events_for_run(run_id, offset, limit)`: paginated, ordered by `sequence ASC`
- `get_event_by_id(event_id)`: single event lookup by UUID
- `list_events_for_node(run_id, node_id)`: filtered by node, ordered by `sequence ASC`
- No update or delete methods — append-only by design; duplicate `event_id` fails with PK violation
- Sequence is per-run (not global); each run starts at 1
- Error type: `EventRepoError` (wraps `rusqlite::Error` and `serde_json::Error`)

---

## 12. Proposed repository/module structure

```text
agent-arcade/
  apps/
    desktop/
      src/                 # React/TS frontend
      src-tauri/           # Tauri glue
  crates/
    workflow-model/        # definitions for nodes/edges/workflows
    event-model/           # typed event schema and payloads
    core-engine/           # state machines, scheduler, run coordinator
    runtime-adapters/      # CLI/tool adapters
    persistence/           # SQLite access layer
    simulation/            # isolated mock simulation (ENGINE-900)
  docs/
    architecture/
    decisions/
  schemas/
    workflow.schema.json
    run-event.schema.json
  examples/
    plan-execute-critique-approve/
```

---

## 13. Architectural risks

### Risk 1 — State leakage between design-time and run-time
Mitigation:
- strictly separate workflow definition from run instance state

### Risk 2 — Replay drift
Mitigation:
- event-first design
- immutable run history
- deterministic state transitions

### Risk 3 — CLI side effects become opaque
Mitigation:
- log command metadata
- capture stdout/stderr
- track working directory and exit status
- detect changed files where practical

**v1 decision (DEC-003):** Changed file detection is deferred to v1.1. The `CommandExecutionCompleted` event carries stdout, stderr, exit code, cwd, and duration — sufficient for v1 replay and debugging. The v1.1 approach is `git status --porcelain` before/after execution, with `None` as fallback for non-git workspaces. File system watcher approaches (inotify/FSEvents/ReadDirectoryChangesW) are ruled out due to cross-platform complexity and false-positive noise.

### Risk 4 — UI over-focus on aesthetics
Mitigation:
- keep debugging and inspection usability as the primary design standard

### Risk 5 — Adapter sprawl
Mitigation:
- ship a minimal CLI wrapper abstraction first
- do not chase broad integrations early

### Risk 6 — IPC contract drift between Rust and TypeScript
The Tauri bridge is the hardest boundary to catch at compile time. If a Rust command renames a field or changes a return type, the TypeScript caller silently receives `unknown`.

Mitigation:
- define all IPC contracts in `docs/TAURI_IPC_CONTRACT.md` before implementing run-lifecycle commands
- mirror every contract as a TypeScript interface in `apps/desktop/src/types/ipc.ts`
- use a typed `invokeTyped<T>()` wrapper at every call site — never cast `unknown` inline
- see workboard task **QA-001** (must complete before TAURI-002, TAURI-003, TAURI-004)

### Implementation notes (ENGINE-005)
- `RouterEvaluator` in `crates/core-engine/src/execution/mod.rs` — pure evaluator for outgoing edge conditions
- `RouteDecision` enum: `Routed { selected_edge_ids, skipped_node_ids, reason }` or `NoMatch { reason }`
- Edge evaluation per `ConditionKind`: `Always` → always active; `OnSuccess` → active if source Succeeded; `OnFailure` → active if source Failed; `Expression` → matched via `{"key": "<k>", "equals": <v>}` against source node's `output` JSON
- `apply_routing()` in execution module: called after every node reaches a terminal status; skips non-selected downstream nodes, emits `router.evaluated`, `router.branch_selected` (or `router.no_match`) events
- `NoMatch` causes immediate `run.failed` regardless of whether the source node succeeded or failed
- Scheduler updated: `Failed` and `Cancelled` predecessors are now treated as terminal (alongside `Succeeded`/`Skipped`), enabling `OnFailure`-routed successors to be picked up
- `RunCoordinator::skip_node` transitions a node Ready/Queued → Skipped; `emit_event` appends a pre-built event to the log

### Implementation notes (ENGINE-004)
- `RunCoordinator<L: EventLog>` in `crates/core-engine/src/coordinator.rs` owns all live run state
- `transition_run(RunTransitionInput)` drives run-level state machine, emits `RunEvent` via `EventLog`
- `transition_node(node_id, NodeTransitionInput)` drives per-node state machine, emits node events
- `complete_node_success(node_id, duration_ms)` — increments `steps_executed`, enforces `max_steps` guardrail, auto-succeeds run when all nodes are terminal
- `fail_node(node_id, reason, retries_remaining)` — schedules retry (Failed→Queued) if retries > 0; otherwise fails the run
- `pause_for_review(node_id, reason)` — transitions node Running→Waiting, run Running→Paused
- `approve_review(node_id, comment)` — emits `review.approved`, transitions node Waiting→Running→Succeeded, run Paused→Running (auto-succeeds if all nodes terminal)
- `reject_review(node_id, reason)` — emits `review.rejected`, transitions node to Failed, run to Failed
- `retry_review(review_node_id, target_node_id, comment)` — emits `review.retry_requested`, succeeds review node, re-queues target node via ScheduleRetry
- `cancel(reason)` — valid from Running or Paused; emits `run.cancelled`
- `EventLog` trait is the injection point for the persistence layer; tests use `InMemoryEventLog`
- `RunScheduler` in `crates/core-engine/src/scheduler/mod.rs` — `next_ready_nodes` returns nodes whose predecessors are all Succeeded/Skipped; `topological_order` uses Kahn's algorithm
- `ExecutionDriver` in `crates/core-engine/src/execution/mod.rs` — async driver that loops scheduler→coordinator→adapter; `NodeExecutor` trait injectable; `StubNodeExecutor` used in tests

### Implementation notes (ENGINE-006)
- Human review gate handler in `crates/core-engine/src/review/mod.rs`
- `ReviewDecision` enum: `Approve`, `Reject`, `Retry` — dispatched via `handle_review_decision()` to coordinator methods
- `pause_for_review` emits `review.required` with `blocking: true` and the four standard `available_actions`
- `approve_review` emits `review.approved`, transitions node Waiting→Running→Succeeded, run resumes; if all nodes terminal, run auto-succeeds
- `reject_review` emits `review.rejected`, resumes run, then fails the review node (no retries), which fails the run
- `retry_review` emits `review.retry_requested`, succeeds the review node, re-queues the target node (Failed→Queued via ScheduleRetry)
- `HumanReviewEventKind` gained `event_type_str()` and `payload_value()` methods; `RunEvent::from_review_kind()` added for envelope construction

### Risk 7 — Engine implementation without executable specs
The run coordinator and workflow validator are the most load-bearing Rust components. Implementing them without prior test definitions allows silent correctness assumptions to accumulate.

Mitigation:
- write failing unit tests for `WorkflowValidator` and `RunCoordinator` before implementation begins
- tests define the error vocabulary (`ValidationError`, `StateTransitionError`) used system-wide
- use trait injection for the event log in coordinator tests — no SQLite dependency in unit tests
- see workboard task **QA-002** (must complete before ENGINE-003, ENGINE-004)

### Implementation notes (TAURI-005)
- Settings commands: `get_settings`, `set_setting`, `open_workspace_picker` in `apps/desktop/src-tauri/src/commands/mod.rs`
- `get_settings` returns all stored settings as `Vec<SettingEntry>` (ordered by key) via `SettingsRepository::list_settings()`
- `set_setting(key, value)` upserts any JSON value via `SettingsRepository::set_setting()`
- `open_workspace_picker` uses `tauri-plugin-dialog` (`tauri_plugin_dialog::DialogExt`) to show the native OS folder picker; the selected path is persisted under the `workspace_root` key and returned to the frontend; returns `null` if the user cancels
- Dialog result is bridged to the async command via a `tokio::sync::oneshot` channel — the dialog callback sends into the channel; the command awaits it
- `tauri-plugin-dialog = "2"` added to `apps/desktop/src-tauri/Cargo.toml`; plugin initialized via `.plugin(tauri_plugin_dialog::init())` in `lib.rs`

### Implementation notes (TAURI-004)
- Event bridge in `apps/desktop/src-tauri/src/bridge/mod.rs` — thin forwarding layer between engine events and the frontend
- `TauriEventLog` implements `EventLog` and is injected into `RunCoordinator`
- On every `append()`:
  1. Persist to SQLite via `EventRepository::append_event()`
  2. Emit `run_event_appended` — carries the full `RunEvent` for all event families (run, node, command, routing, memory, review, guardrail)
  3. Emit `run_status_changed` for run lifecycle events (old/new status pair)
  4. Emit `node_status_changed` for node lifecycle events (with `attempt` extracted from payload)
  5. Emit `human_review_requested` for `review.required` events (reason, available_actions)
- The bridge tracks `node_statuses: HashMap<Uuid, NodeStatus>` solely to compute old→new deltas for `node_status_changed`
- Frontend subscribes via `@tauri-apps/api` `listen()` — never polls
- Payload structs: `RunStatusChangedPayload`, `NodeStatusChangedPayload`, `RunEventAppendedPayload`, `HumanReviewRequestedPayload`

### Implementation notes (TAURI-003)
- Human review command: `submit_human_review_decision` in `apps/desktop/src-tauri/src/commands/mod.rs`
- IPC-facing `HumanReviewDecision` enum: `Approved`, `Rejected`, `RetryRequested` — serde-tagged by `type` field
- Command sends a `ReviewMessage` (node_id + `ReviewDecision`) through a `tokio::sync::mpsc` channel to the paused background task
- Background execution loop detects `HumanReview` nodes via `NodeKind::HumanReview`, calls `coordinator.pause_for_review()` instead of auto-completing
- When paused, the loop `tokio::select!`s between the review channel and a cancellation poll; on receiving a decision, dispatches via `handle_review_decision()`
- `AppState` gained `review_senders: Mutex<HashMap<Uuid, mpsc::Sender<ReviewMessage>>>` — `start_run` creates the channel; the command looks up the sender by `run_id`
- Events are emitted automatically by the coordinator methods (`review.approved`, `review.rejected`, `review.retry_requested`) through `TauriEventLog`

### Implementation notes (TAURI-002)
- Run lifecycle commands: `create_run`, `start_run`, `cancel_run`, `get_run`, `list_runs_for_workflow`
- `AppState` updated: `db` is now `Arc<Mutex<Db>>` (shared with background tasks); `active_runs: Mutex<HashMap<Uuid, Arc<AtomicBool>>>` tracks per-run cancellation flags; `review_senders: Mutex<HashMap<Uuid, mpsc::Sender<ReviewMessage>>>` for human review channels
- `start_run` uses `tokio::spawn` to launch `run_workflow_background` and returns immediately — does not block the `invoke()` call
- Background task drives run through `Created → Validating → Ready → Running`, initializes node snapshots in `Ready` state, runs step loop with human review support, persists final status
- Cancellation: `cancel_run` sets the `AtomicBool` flag; the background loop checks it before each step and calls `coordinator.cancel()`
- Stub execution semantics removed (TAURI-006); HumanReview nodes pause for operator decision
- `dispatch_node_execution` in `commands/mod.rs` routes by `NodeKind`: `Tool` → `CliAdapter`, `Agent` → `AgentCliAdapter`, Start/End/Router/Memory → immediate success
- `CommandEventKind`/`AgentEventKind` events from adapters are serialized as `RunEvent`s via `command_kind_to_run_event`/`agent_kind_to_run_event` and forwarded through `coordinator.emit_event` → `TauriEventLog` → Tauri frontend
- Adapter exit codes and `AdapterError` results drive `fail_node(retries_remaining)` instead of unconditional success
- `runtime-adapters` added as a direct dependency of `agent-arcade`

### Implementation notes (TAURI-001)
- Workflow CRUD commands: `apps/desktop/src-tauri/src/commands/mod.rs`
- Commands registered: `create_workflow`, `get_workflow`, `list_workflows`, `update_workflow`, `delete_workflow`, `import_workflow`, `export_workflow`
- Shared database state: `AppState { db: Arc<Mutex<Db>> }` managed via `app.manage()` in the Tauri `setup` hook
- Database file opened from `app_data_dir()` at startup; migrations run automatically on open
- All command handlers delegate to `persistence::repositories::workflows` — no engine logic in command layer
- Error type: `CmdError { message: String }` implements `Serialize` for Tauri `invoke()` error responses
- `delete_workflow` also added to `persistence::repositories::workflows` (removes versions first, then the workflow row)

---

## 14. Testing architecture

See [`docs/TESTING.md`](TESTING.md) for the full testing strategy.

Summary:
- **Rust unit tests** (`cargo test`) cover the core engine, state machines, event model, and persistence
- **Frontend component tests** (Vitest + React Testing Library) cover React components and hooks with mocked Tauri APIs
- **E2E tests** (`tauri-driver` + WebdriverIO) cover full app flows against a real Tauri build

Production Tauri E2E uses tauri-driver + WebdriverIO because Playwright cannot drive its native webview. The isolated renderer lab also uses Playwright for headless browser coverage (section 16).

### Quality gates for the critical integration path

Before any run-lifecycle or event-bridge Tauri command is implemented, two quality gates must be satisfied:

1. **QA-001 — IPC boundary contract**: `docs/TAURI_IPC_CONTRACT.md` must exist and cover every `invoke()` command and `listen()` event for the run lifecycle. `apps/desktop/src/types/ipc.ts` must export typed interfaces mirroring the contract. This gate blocks TAURI-002, TAURI-003, TAURI-004.

2. **QA-002 — Engine test-first mandate**: Failing unit tests for `WorkflowValidator` and `RunCoordinator` must be committed before ENGINE-003 or ENGINE-004 implementation begins. The tests define the error types and state transition contracts that the rest of the system depends on. This gate blocks ENGINE-003, ENGINE-004.

---

## 15. Future expansion points

Deferred, but architecture should not block them:
- external runtime monitoring mode
- plugin SDK
- simulation and cost modeling
- framework adapters
- persistent project memory
- collaboration/cloud sync

## 16. Accepted WSL visual prototype baseline (DEC-016)

The isolated `experiments/renderer-lab/` baseline uses pinned PixiJS 8.22 with
Canvas selected explicitly, HTML/React inspection and one Rust visual sampler
compiled natively and to WASM. This is accepted for WSL prototype iteration;
it does not replace the production desktop renderer or change execution ownership.
PNG+JSON asset metadata and bulk scene sampling separate authoring, playback and
drawing. Native Windows and physical platform verification remain open.

The lab uses Playwright for headless browser captures. Native Tauri inspection
uses tauri-driver/WebKitWebDriver on a private display; the existing production
E2E strategy is unchanged. See DEC-016 and the lab handoff for results/limits.
