# Testing

## Overview

The current Agent Arcade implementation is a Tauri desktop application. The
existing layers/runbooks below remain migration regression coverage. The accepted
PigeonCoop direction (DEC-014) adds assistant-owned reporting, CLI/MCP, optional
terminal/desktop clients, and mock simulation. Recording (FOUND-900/903), the
headless CLI (FOUND-901), the MCP stdio server (FOUND-902) and mock simulation
(ENGINE-900) are implemented; the
other target paths are not yet.

## Target verification matrix (DEC-014)

Native Windows and native Linux execution are both v1 release gates. Record
results separately: a WSL/Linux pass does not verify native Windows behavior.
Native Windows checks run on a separate Windows machine where Rust build outputs
can execute (the primary machine returns OS error 5); CI runners are optional
extra coverage (DEC-017).
Use native toolchains/checkouts; no repository move is required by this doc edit.
Headless tests/builds must not initialize Tauri or require a display/WebKit.

| Surface | Required behavior |
|---|---|
| Recording boundary | Invalid identities/transitions rejected; durable acknowledgment; idempotent retries; conflicting duplicates rejected; stable replay order |
| Sources and gaps | Assistant assertions distinguishable from captured evidence; missing artifacts and contact loss remain visible; no fabricated terminal state |
| Hook capture | Claude Code and Codex hook/transcript fixtures per supported harness version map to the expected source tiers; unsupported capabilities recorded as missing |
| Concurrency | Several processes appending to one SQLite database under contention keep unique report identities and gapless per-run order |
| Redaction | Seeded secrets never reach the database or exports; each redaction appears as a typed gap; prune removes expired data only |
| CLI | Machine output parses under redirection; diagnostics separate; no TTY/display requirement; nonzero failure exits |
| MCP | Protocol-clean stdio; same operations/projections as CLI; reconnect does not adopt or dispatch a run |
| Built-in template | Accepted plan precedes board writes; dependency readiness; one fresh worker/task per cycle in its own worktree; explicit tasks/iterations bound; JSON summaries schema-validated; stop on failure, blocking, malformed summary, or no progress |
| Skill evals | Scripted runs with stubbed workers check bound-before-dispatch, each halt condition and one task per cycle for both supported harnesses |
| Control | Request, acknowledgment, and outcome remain distinct; hooks deliver pending requests and record delivery; disconnected owner cannot report a completed cancel or manufacture approval |
| Owner/viewer lifecycle | Viewer closure leaves owner work unaffected; recorder restart does not retry/adopt; reopening backfills then follows without gaps/duplicates |
| Project evidence | Board/plan revisions retained; dirty baseline attribution explicit; missing/skipped checks never become passes |
| Simulation | Explicit mock outcomes exercise routes/review/retry/limits; no real agent/shell/network calls or repository writes; isolated storage |
| Replay and migration | No side effects; legacy histories remain readable without invented provenance; real/simulation modes remain separate |
| Optional viewers | Desktop and terminal match persisted state/evidence on both OSes; pending and stale states remain legible |
| Native integration | OS-specific shell/argv/quoting, spaced/non-ASCII paths, PTYs, process trees/cancellation, permissions and changed-file capture verified |
| Distribution | Headless install and first recorded workflow without desktop dependencies; optional viewer attachment on Windows and Linux |

DEC-015 visual verification adds paired desktop/terminal fixtures for session
character identity, task/phase stations, selected evidence, reduced-motion/static
poses, stale contact, scrubbed replay, missing-new-art text fallbacks, resizing,
and ASCII-only/reduced-color terminals. Verify that legacy RPG/city/pigeon art
does not load in the replacement UI, including fallbacks. Desktop checks cover
1280x720, 1440x900, and 1920x1080; terminal checks cover a compact 80x24 layout and
a larger layout on native Windows and Linux. New art must not reduce readability
of controls, paths, command output, or diffs.

The movement/interaction prototype verifies approach -> face target -> interact
-> settle with stable foot anchors, two-character offsets and clip timing. Cover
stale contact, cancellation/interruption, replay seeks, immediate/static reduced-
motion poses and terminal text fallback. Advancing/skipping playback must not
change workflow status, start workers or delay accepted outcomes. Replay must
reconstruct scene state without playing obsolete approach-animation backlogs.

Use deterministic fixtures and stub assistant reporters for most integration
coverage. Test simulator isolation by failing any attempted real-executor call
and asserting no selected-repository changes, not merely by checking UI labels.
Add an opt-in real-harness smoke path per supported OS/capability; do not infer
support from an old provider registry or historical desktop E2E result.

Mock simulation (`cargo test -p simulation`, ENGINE-900): `tests/fixtures.rs`
runs success, failure, review approve/reject/unscripted, node retry, review
retry, expression routing, `max_steps` limit and task-loop bound fixtures twice,
records them in an isolated simulation store, and asserts replay reproduces the
trace and final run/node state and that re-recording is an idempotent
duplicate. `tests/isolation.rs` scans manifests and sources for executor,
process, network and filesystem paths, runs node commands that would write
marker files into a temporary repository and call a loopback probe (asserting
an unchanged repository and no connection), and checks the store refuses real
history and a simulated run cannot continue as a real run.

Existing check commands below remain current. New CLI/MCP/TUI build/test commands
must be documented when their targets exist; none are introduced by this pass.

## Existing desktop verification

| Layer | What it covers | Tooling |
|---|---|---|
| Rust unit tests | Core engine, state machines, event model, persistence, adapters | `cargo test` |
| Frontend component tests | React/TS components and hooks in isolation | Vitest + React Testing Library |
| E2E tests | Full app running against a real build | `tauri-driver` + WebdriverIO |

---

## Why not Playwright?

Playwright controls browsers via CDP (Chrome DevTools Protocol). Tauri uses the **OS native webview** — WebView2 on Windows, WKWebView on macOS, WebKitGTK on Linux — which is not a browser instance Playwright can attach to.

Tauri exposes WebDriver support via `tauri-driver`, which is compatible with **WebdriverIO** and **selenium-webdriver**. Use those for E2E testing, not Playwright.

---

## 1. Rust unit tests

### Scope
- `crates/workflow-model` — definition construction, validation, edge cases
- `crates/event-model` — event serialization/deserialization, field contracts
- `crates/core-engine` — state machine transitions, scheduler logic, routing rules, guardrail enforcement
- `crates/runtime-adapters` — adapter interface contracts, mock command execution
- `crates/persistence` — repository queries, event log append behavior, run lookup

### Running
```bash
cargo test                        # all crates
cargo test -p core-engine         # specific crate
cargo test -p core-engine scheduler  # specific module
```

### Guidelines
- Test state machine transitions exhaustively — every valid and invalid transition
- Test event emission: every state transition should produce the expected typed event
- Use in-memory SQLite (`:memory:`) for persistence tests — never hit a real file in unit tests
- Mock CLI adapter execution; do not spawn real processes in unit tests
- Keep tests deterministic — no timers, no randomness, no external I/O

### runtime-adapters test suite (ADAPT-004)

The `runtime-adapters` crate has tests at two levels:

**Inline tests** (in each module):
- `cli/mod.rs` — prepare/execute/abort for CliAdapter; stdout, stderr, nonzero exit, timeout
- `mock/mod.rs` — MockAdapter configure/emit/error
- `agent.rs` — AgentCliAdapter prepare, execute, output modes, timeout

**Dedicated test suite** (`src/tests/`):
- `cli_adapter.rs` — **strict event ordering** (Prepared → Started → Stdout* → Completed, Prepared → Started → Failed on timeout), timeout reason string assertions, stderr event emission, nonzero exit behavior
- `mock_adapter.rs` — MockAdapter via `dyn Adapter` trait dispatch, event emission order preservation, empty/multi-event configs, abort idempotency

**Running specific test groups:**
```bash
cargo test -p runtime-adapters tests::cli_adapter    # strict ordering + timeout reason
cargo test -p runtime-adapters tests::mock_adapter   # mock/dyn-trait tests
```

**Live agent CLI tests** (`tests/live_agent_claude.rs`):
`#[ignore]`d integration tests that spawn the real installed `claude` binary.
They require network access and Claude credentials, so they are excluded from
normal `cargo test` runs. Coverage:
- pipe path happy case (event sequence + output for a real model)
- pipe path failure case (invalid model ID → non-zero exit → `Failed` event)
- interactive PTY path (DEC-009): real headed session, Stop-hook turn
  detection, transcript-derived output, `session_id` on `agent.started`,
  terminal byte streaming (uses the repo root as workspace so the
  workspace-trust dialog does not block)

```bash
cargo test -p runtime-adapters --test live_agent_claude -- --ignored --nocapture
```

### persistence test suite (PERSIST-006)

The `persistence` crate has tests at two levels:

**Inline tests** (in each module):
- `sqlite/mod.rs` — `Db::open_in_memory`, migration idempotency, all expected tables created, file-based DB opens in WAL mode, upgrade from a v1-only database keeps legacy events readable without tiers, `reports` table rejects duplicate `report_id`/sequence, unknown tiers, `replay` mode and non-assertion simulation rows (EVENT-900)
- `repositories/workflows.rs` — save/get, missing returns None, list all, versioning, specific version, delete
- `repositories/runs.rs` — create/get, missing returns None, update status, list for workflow, empty list, get_active_runs
- `repositories/events.rs` — append/get, duplicate event_id rejected, list in sequence order, pagination, get_event_by_id missing, list_for_node filters, demo workflow replay, sequence numbers per run
- `repositories/settings.rs` — missing key returns None, set/get roundtrip, overwrite, list ordered, empty list, complex JSON values

**Dedicated test suite** (`src/tests/`):
- `workflows.rs` — full node+metadata serialization roundtrip, upsert semantics, latest-version-per-workflow list, specific version retrieval, delete nonexistent is no-op, multi-workflow independence, Agent/Tool config round-trip
- `runs.rs` — full lifecycle progression (Created → Validating → Running → Paused → Succeeded), Cancelled and Failed terminal states, cross-workflow isolation, get_active_runs excludes all terminal statuses, all non-terminal statuses included in active, workspace_root preserved verbatim
- `events.rs` — causation/correlation ID round-trip, node_id Some/None both preserved, cross-run isolation, empty run returns empty list, complex payload JSON, list_for_node empty when no node events, per-run sequence independence
- `settings.rs` — null/integer/float/bool/array JSON primitives, similar key names isolated, overwrite preserves sibling keys, list ordering is lexicographic, idempotent set_setting, deeply nested object
- `recording.rs` (FOUND-900) — gapless per-run sequences, identical retry acknowledged without a row, conflicting `report_id` rejected, invalid report leaves rows and projection unchanged, merged legacy-then-report view, cursor backfill/follow, task-cycle query, `contact_lost` as a coverage gap (no run status written), control request pending until outcome, reopening the database only reads. `concurrent_writer_processes_get_unique_ids_and_gapless_sequences` re-executes the test binary as 4 writer processes (`contention_writer_child`, a no-op without its env vars) against one temporary WAL database and checks unique identities and gapless sequences for two runs. It and the reopen test use temporary files (removed afterwards) because they verify multi-process and restart behavior.
- `redaction.rs` (FOUND-903) — seeds secrets (runtime-assembled token shapes, a sensitive env value, a project pattern, `.env` content, env-container values) into hook, command-output, transcript and artifact reports and asserts none appear in any database text column or in `export_run`; each redaction is a typed gap at the expected pointer/reason/rule in `redaction_gaps`, `run_records` and `inspect_run`; redacted retries stay idempotent; transcript content is dropped (coverage `partial`) until `full_transcript` is enabled; invalid policy patterns are rejected; prune is refused without retention, deletes only runs whose newest record is past the cutoff (a run with any newer record is kept whole), and every prune is recorded; export redacts legacy events.

**Running specific test groups:**
```bash
cargo test -p persistence tests::workflows   # workflow CRUD
cargo test -p persistence tests::runs        # run CRUD + status
cargo test -p persistence tests::events      # event log append/query
cargo test -p persistence tests::settings    # key-value settings
cargo test -p persistence tests::recording   # shared Recorder + multi-process contention
cargo test -p persistence tests::redaction   # redaction, transcript policy, prune, export
```

### Headless CLI suite (FOUND-901)

`crates/cli/tests/cli.rs` runs the built `pigeoncoop` binary with stdin, stdout and
stderr piped (no TTY) and `DISPLAY`/`WAYLAND_DISPLAY` removed, against a
temporary database per test. Each call asserts stdout is exactly one JSON line
with `cli_output_version`. Covered: workflow validation (`workflow_invalid`, exit
3), usage/input errors with diagnostics only on stderr, pinned run owner on
`run open` (`conflict`, exit 4), report append idempotency and batch failure
details, cursor backfill/reconnect/follow over `run history`, hook with no open
run, the control request lifecycle (requested, delivered once by the hook,
owner-only acknowledgment/outcome, `not_found`), and policy/redaction gaps/export
/prune through the CLI. `recording.rs` also checks owner/revision/mode pinning
(`run_owner_revision_and_mode_are_pinned_by_first_report`).

```bash
cargo test -p pigeoncoop-cli
cargo tree -p pigeoncoop-cli | grep -iE "tauri|webkit|gtk|wry"   # expect no output
```

### MCP server suite (FOUND-902)

`crates/cli/tests/mcp.rs` runs `pigeoncoop --db PATH mcp` as a subprocess with
piped stdio and asserts every stdout line is one JSON-RPC 2.0 message. Covered:
initialization gate, pinned version `2025-11-25` and fallback for unsupported
client versions, protocol vs tool-execution errors, no hook/orchestration tools,
diagnostics only on stderr, clean exit on EOF; CLI and MCP fixtures (same run id,
reports and request id, run in separate databases) yielding identical
`run history`/`run export`/`run gaps` and `run inspect` (differing only in request
origin `cli`/`mcp`) after dropping `*_at` wall-clock fields; reconnect (new
process) returning `duplicate` acks, an empty page from the saved cursor and
`conflict` for another session opening or reporting into the run; and distinct
control phases (no delivered/acknowledged state from creating a request,
`delivered` not reportable, owner-only acknowledgment, outcome required).
Unit tests in `src/mcp.rs` cover version negotiation, malformed messages and
argument-to-command mapping (unknown/missing arguments, enum values, values
starting with `-`).

```bash
cargo test -p pigeoncoop-cli --test mcp
cargo test -p pigeoncoop-cli --lib mcp
```

### Versioned report contract (EVENT-900)

`crates/event-model/src/tests/report.rs` loads every example in `schemas/examples/`
and requires Rust to accept `valid-*` and reject `invalid-*` files, plus tests for
duplicate/conflict classification, source-tier evidence rules, simulation and
control-phase rules, worker-summary/cycle agreement and legacy provenance. The
same examples are checked against the JSON Schemas with ajv:

```bash
cargo test -p event-model tests::report
schemas/validate-examples.sh   # needs npx; uses ajv-cli@5 + ajv-formats@2
```

Add a `valid-*`/`invalid-*` pair for every new schema rule, and list new files in
the Rust test arrays.

### core-engine test suite (ENGINE-008)

The `core-engine` crate has comprehensive unit tests organized in two layers:

**Inline tests** (in each module):
- `state_machine/mod.rs` — run state machine happy paths, invalid transitions, lifecycle walkthroughs
- `state_machine/node.rs` — node state machine happy paths, retry semantics, lifecycle walkthroughs
- `scheduler/mod.rs` — next_ready_nodes, topological ordering
- `execution/mod.rs` — RouterEvaluator, ExecutionDriver with StubNodeExecutor, guardrail integration
- `review/mod.rs` — review handler dispatch (approve/reject/retry)

**Dedicated test suite** (`src/tests/`):
- `run_transitions.rs` — **exhaustive** run state machine matrix: all 10 valid and all 62 invalid (status, trigger) pairs verified, event payload data assertions, terminal state verification
- `node_transitions.rs` — **exhaustive** node state machine matrix: all 12 valid and all 78 invalid (status, trigger) pairs verified, attempt counter semantics, event payload assertions
- `validation.rs` — validate_to_result wrapper, combined error reporting, edge reference validation, large graph (20-node chain, diamond)
- `scheduler.rs` — predecessor terminal states (Succeeded, Skipped, Failed, Cancelled), diamond graph parallelism, missing snapshots, empty workflows
- `routing.rs` — all ConditionKind variants (Always, OnSuccess, OnFailure, Expression), mixed-edge routing, malformed payloads, type mismatches
- `review.rs` — pause/approve/reject/retry flows, event emission assertions, error cases (nonexistent nodes, invalid states)
- `guardrails.rs` — max_steps (warning threshold, exceeded, unlimited), max_runtime_ms, max_retries exhaustion, warning/exceeded ordering, within-limits workflow

**Running specific test groups:**
```bash
cargo test -p core-engine tests::run_transitions    # exhaustive run state machine
cargo test -p core-engine tests::node_transitions   # exhaustive node state machine
cargo test -p core-engine tests::routing            # routing rules
cargo test -p core-engine tests::review             # human review flows
cargo test -p core-engine tests::guardrails         # guardrail enforcement
```

---

## 2. Frontend component tests

### Scope
- React components (nodes, canvas, panels, overlays)
- Custom hooks (run state, replay timeline, builder graph)
- State derivation from engine events

### Tooling
- **Vitest** — test runner (integrates with Vite/Tauri frontend build)
- **React Testing Library** — component rendering and interaction
- **Mock `@tauri-apps/api`** — mock all `invoke()` calls; never hit the real Rust backend in component tests

### Running
```bash
cd apps/desktop
npm test          # or: npx vitest
```

### Tauri API mock pattern

All Tauri API mocks are registered globally in `apps/desktop/src/__tests__/setup.ts`, which is loaded by Vitest before every test file via `vite.config.ts → test.setupFiles`.

**Core (invoke):**
```ts
vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
}));
```

**Event bridge (listen / emit / once):** required for any component that subscribes to live backend events.
```ts
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(() => Promise.resolve(() => {})),  // returns no-op unlisten fn
  once:   vi.fn(() => Promise.resolve(() => {})),
  emit:   vi.fn(() => Promise.resolve()),
}));
```

Set up per-test return values:
```ts
import { invoke } from '@tauri-apps/api/core';
const mockInvoke = invoke as ReturnType<typeof vi.fn>;
mockInvoke.mockResolvedValueOnce({ status: 'Running', nodes: [] });
```

Components that call `listen()` inside a `useEffect` must call the returned unlisten function on cleanup. Tests can verify this by inspecting the mock's call count and return value.

For typed IPC interactions, use the interfaces from `apps/desktop/src/types/ipc.ts` (defined by QA-001). Do not cast `invoke` return values as `any` or `unknown` inline.

### Guidelines
- Components must not contain execution logic — test rendering and interaction only
- Design-surface tests: graph manipulation, node palette, edge creation, validation display
- Run-surface tests: correct rendering of node states derived from mocked events, timeline scrubbing, event inspector display
- Do not test Tauri bridge behavior in component tests
- All new components using `listen()` must have at least one test asserting correct unlisten cleanup

### Workspace shell test suite (DEC-011)

The four routed-view suites (`BuilderView`/`LiveRunView`/`ReplayView`/`LibraryView`) were replaced by the unified-workspace suites below when DEC-011 landed.

**`apps/desktop/src/__tests__/App.test.tsx`** covers the shell:

**Layout and library** — top bar, sidebar and design surface render; workflows load on start and the first one opens onto the canvas; sidebar selection loads another workflow; New starts an empty untitled canvas.

**Top-bar actions** — Save calls `create_workflow` for a new canvas and `update_workflow` for a loaded one; Validate reports success in the status area and surfaces errors in the validation overlay; the native workspace picker applies a selected directory; Delete asks for confirmation, calls `delete_workflow` and opens the next workflow (declined confirmation is a no-op).

**Run flow** — Run without a workspace folder shows an inline error and creates nothing; Run saves, creates and starts the run, then opens the run surface; "Edit workflow" returns to the design surface; the workspace folder persists via `localStorage`.

**Global subscriptions** — an app-wide `run_status_changed` listener updates sidebar run chips even when the run is not open on the stage.

**`apps/desktop/src/__tests__/WorkflowSidebar.test.tsx`** covers the presentational sidebar: workflow list and empty state, selection callbacks for workflows and runs, run sublist with status chips, New/Import/Export/Delete affordances (Export/Delete only on the selected card), file import piping JSON to `onImport`, and the error banner.

**`apps/desktop/src/__tests__/DesignSurface.test.tsx`** covers the design stage: palette renders all 7 node types, validation overlay show/hide/dismiss, and the `buildWorkflow()` handle serializing canvas nodes/edges into a `WorkflowDefinition`.

**`apps/desktop/src/__tests__/NodePalette.test.tsx`** covers:

All 7 palette items render; clicking each item calls `onAddNode` with the correct kind; keyboard Enter triggers `onAddNode`; drag start sets `dataTransfer` with `application/reactflow`.

**`apps/desktop/src/__tests__/NodeInspector.test.tsx`** covers:

**Kind header** — `START`, `END`, `AGENT`, `TOOL`, `ROUTER`, `MEMORY`, `HUMAN REVIEW` labels for each node kind.

**Start / End** — shows "no configuration" message; no CONFIG section rendered.

**Per-kind config forms** — agent (prompt textarea, command/model/provider inputs, output mode select); tool (command, shell, timeout); memory (key, scope, operation); router (ROUTING RULES section, Add Rule button, new rule row on click, `onUpdateConfig` called with new rule); human_review (prompt, reason, actions).

**Label editing** — `onUpdateLabel` called when label input changes.

**Config editing callbacks** — `onUpdateConfig` called when agent prompt, tool command, memory key, or human_review reason changes.

**Retry policy** — `onUpdateRetryPolicy` called when `max_retries` or `max_runtime_ms` inputs change.

**`apps/desktop/src/__tests__/WorkflowCanvas.test.tsx`** covers:

**getFlowData** — loads nodes and edges from a `WorkflowDefinition` prop; returns empty arrays when no workflow given.

**addNode (imperative handle)** — `setNodes` called with an updater that appends a correctly-typed node; uses provided position; stagger-places click-added nodes; appends to existing nodes.

**updateNodeLabel (imperative handle)** — `setNodes` called with an updater that replaces the label for the target node id.

**onNodeSelect callback** — called with the node when exactly one node is selected; called with `null` on cleared selection and on multi-selection.

**Edge creation (EdgeConditionDialog)** — triggered by `onConnect`; shows EDGE CONDITION dialog with all four condition buttons and descriptions; dismiss via × button; dismiss via overlay click; selecting a condition closes the dialog and calls `setEdges` with an updater that appends the edge; edge data carries the correct `condition_kind`.

**Reactflow callback capture pattern:** `WorkflowCanvas.test.tsx` uses `vi.hoisted()` to create a `hooks` object that the local `vi.mock("reactflow", ...)` factory writes into. This lets tests invoke `onConnect` and `onSelectionChange` directly without a real browser drag gesture.

### Run surface test suite (DEC-011)

`apps/desktop/src/__tests__/RunPanel.test.tsx` covers:

**Subscriptions and backfill** — registration of `run_status_changed`, `run_event_appended` and `human_review_requested` listeners; persisted-log backfill via `list_events_for_run` on open; dedupe of events arriving from both backfill and the stream; filtering out events for other runs; listener cleanup on unmount; status transitions notified to the shell via `onRunStatusChange`.

**Live tail and scrubbing** — events render in sequence order; the panel defaults to the latest event (live tail) and shows a LIVE badge for active runs; clicking an earlier event or scrubbing the range slider rewinds the detail/graph to that point; jump-to-latest returns to the tail; the OUTPUT tab shows command output only up to the scrub position; event feed items are color-coded by family.

**Run controls** — Start shown only for created/ready runs and calls `start_run` (also via Ctrl+Enter); Cancel calls `cancel_run` for active runs and is disabled for terminal ones (Ctrl+. respected accordingly).

**Human review** — panel appears when `human_review_requested` fires for this run, ignores other runs, and submits decisions through mocked `invoke()`.

**Testing pattern note:** Use `getAllByRole("option")` to wait for the event list to render rather than `getByText` on event type names, because the same event type string often appears in both the event list and the event inspector simultaneously.

---

## 3. End-to-end tests

### Scope
- Full application launched as a real Tauri build
- User flows: create workflow, start run, observe live state, inspect replay

### Tooling
- **`tauri-driver`** — Tauri's WebDriver server (ships with Tauri)
- **WebdriverIO** — test runner that connects to `tauri-driver`
- Tests live in `tests/e2e/`

### Setup
```bash
cargo install tauri-driver         # one-time install; installs tauri-driver v2.x

# Step 1: build the debug binary
cd apps/desktop
npm run tauri build -- --debug     # builds target/debug/agent-arcade
cd ../..

# Step 2: in one terminal, start tauri-driver (WebDriver server on localhost:4444)
# On WSL2 / Linux without GPU/DMA-buf support, use these env vars:
GDK_BACKEND=x11 \
WEBKIT_DISABLE_DMABUF_RENDERER=1 \
WEBKIT_DISABLE_COMPOSITING_MODE=1 \
LIBGL_ALWAYS_SOFTWARE=1 \
tauri-driver

# Step 3: in another terminal, run the E2E tests
cd tests/e2e
npm install                        # first time only
npm test
```

**Note:** `wdio-tauri-service` is not available as an npm package. WebdriverIO connects directly to `tauri-driver` via `hostname: localhost, port: 4444` in `wdio.conf.js`. No wdio service is required — just start `tauri-driver` manually before running tests.

**WSL2 / software rendering:** The four env vars above disable GPU/DMA-buf rendering in WebKitGTK, falling back to software rendering. Without them, `tauri-driver` may fail to open the app window (`DRM_IOCTL_MODE_CREATE_DUMB failed`) on WSL2. The `MESA/ZINK` warnings that appear at startup are harmless.

**Missing `WebKitWebDriver`:** On Linux, `tauri-driver` shells out to `WebKitWebDriver`. If `tauri-driver` fails with `can not find binary WebKitWebDriver in the PATH`, install the OS package when possible:
```bash
sudo apt install webkit2gtk-driver
```

If sudo is unavailable in the sandbox, a local extraction is enough for a headed test run:
```bash
rm -rf /tmp/webkit2gtk-driver-extract /tmp/webkit2gtk-driver.deb
apt-get download webkit2gtk-driver
mv webkit2gtk-driver_*_amd64.deb /tmp/webkit2gtk-driver.deb
dpkg-deb -x /tmp/webkit2gtk-driver.deb /tmp/webkit2gtk-driver-extract

GDK_BACKEND=x11 \
WEBKIT_DISABLE_DMABUF_RENDERER=1 \
WEBKIT_DISABLE_COMPOSITING_MODE=1 \
LIBGL_ALWAYS_SOFTWARE=1 \
tauri-driver --native-driver /tmp/webkit2gtk-driver-extract/usr/bin/WebKitWebDriver
```

**Fresh DB on each run:** The app stores its SQLite database at `~/.local/share/com.agent-arcade.dev/agent-arcade.db`. If a previous test run seeded the demo workflow with stale data (e.g. before a `demo-workflow.ts` fix), delete the DB before re-running:
```bash
rm -f ~/.local/share/com.agent-arcade.dev/agent-arcade.db
```

### 2026-07-09 headed sandbox run

A headed full-stack run was verified in this sandbox using the local `WebKitWebDriver` extraction above:

1. `cd apps/desktop && npm run tauri -- build --debug` built `target/debug/agent-arcade`.
2. `tauri-driver --native-driver /tmp/webkit2gtk-driver-extract/usr/bin/WebKitWebDriver` started on `localhost:4444`.
3. `cd tests/e2e && npm test` launched the native Tauri window and drove it through WebdriverIO.

The app launched successfully: `tests/e2e/specs/app.spec.js` passed by reading the `Agent Arcade` window title and finding `#root`. This means the headed Tauri/WebDriver path works in this sandbox when the native WebKit driver is available.

The same run exposed E2E spec drift rather than a Tauri startup problem:

- `builder.spec.js` failed while looking for `[data-testid="workflow-card-null"] .lib-card-name`, indicating the spec was using a null workflow id or stale save/load assumptions.
- `failure.spec.js` failed because `create_workflow` now rejects fixtures missing the required `created_at` field.
- Later `failure.spec.js` assertions cascaded with `runId: null` after workflow creation failed.

When this failure pattern appears, fix the E2E fixtures/spec assumptions before debugging display, WebKit, or Tauri startup.

### WebdriverIO configuration (outline)
```js
// tests/e2e/wdio.conf.js
export const config = {
  runner: 'local',
  specs: ['./specs/**/*.spec.js'],
  maxInstances: 1,   // WebKitWebDriver only supports one session at a time
  hostname: 'localhost',
  port: 4444,
  path: '/',
  // IMPORTANT: tauri:options MUST be in alwaysMatch, not the top-level capability object.
  // tauri-driver's map_capabilities only reads capabilities.alwaysMatch to convert
  // tauri:options → webkitgtk:browserOptions. Placing tauri:options at the top level
  // silently drops it and the binary is never launched.
  capabilities: [{
    alwaysMatch: {
      'tauri:options': {
        application: '../../target/debug/agent-arcade',
      },
    },
  }],
  services: [],   // no service needed; tauri-driver runs as a separate process
  framework: 'mocha',
  reporters: ['spec'],
  mochaOpts: { timeout: 60000 },
};
```

### Priority E2E flows for v1
1. **Builder flow** — open app, create a workflow with all node types, save it (**implemented: `tests/e2e/specs/builder.spec.js`**)
2. **Run flow** — load the demo workflow, start a run, observe node state transitions (**implemented: `tests/e2e/specs/run.spec.js`**)
3. **Human review gate** — run reaches a Human Review node, user approves, run continues (**implemented: `tests/e2e/specs/review.spec.js`**)
4. **Replay flow** — open a completed run, scrub the timeline, inspect events (**implemented: `tests/e2e/specs/replay.spec.js`**)
5. **Failure handling** — run a workflow where a Tool node fails, verify Failed state is shown (**implemented: `tests/e2e/specs/failure.spec.js`**)

### Implemented specs

| Spec | Covers |
|---|---|
| `tests/e2e/specs/app.spec.js` | Smoke test — app launches, window title, root DOM element |
| `tests/e2e/specs/builder.spec.js` | Builder flow — palette node creation on the design surface, top-bar save, edge persistence, sidebar reload and card verification |
| `tests/e2e/specs/run.spec.js` | Run flow — sidebar workflow card, create/start run via IPC, node state transitions via `list_events_for_run`, run-surface assertions (run strip, event-feed backfill, HumanReviewPanel) |
| `tests/e2e/specs/review.spec.js` | Human review gate — run opened via sidebar, run pauses at HumanReview, panel visible, Approve clicked, run resumes to Succeeded, post-approval event log assertions |
| `tests/e2e/specs/replay.spec.js` | Replay flow — complete a run via IPC, sidebar → run surface navigation, timeline scrubbing (first/last/next/prev), node-state overlays, event inspector envelope/payload/node-context panes |
| `tests/e2e/specs/failure.spec.js` | Failure handling — dedicated `start → tool → end` workflow with a Tool node that exits non-zero, run reaches Failed, `.wf-node--failed` renders on the Tool node, node/run event log assertions |

All six specs were ported to the unified-workspace selectors (DEC-011): navigation goes through the workflow sidebar (`workflow-card-*` / `run-card-*` testids) instead of view keyboard shortcuts, and run assertions target `RunPanel`.

### IPC access pattern in E2E tests

E2E specs drive runs via `window.__TAURI_INTERNALS__.invoke()` inside `browser.executeAsync()` rather than purely through the UI. This keeps setup deterministic and avoids races between UI state and run progression. Specs that assert on live run UI (`review.spec.js`, `failure.spec.js`) first open the run through the sidebar (workflow card → run card) so `RunPanel` mounts and registers its event listeners *before* the run is started via IPC — with the DEC-011 backfill this ordering is less critical (the panel reloads the persisted log on open), but it remains the convention.

### Builder flow spec (TEST-002)

`tests/e2e/specs/builder.spec.js` covers the full builder workflow:

1. **Node creation** — starts a fresh canvas via the sidebar's "+ New" button, clicks all 7 palette items (Start, End, Agent, Tool, Router, Memory, Review), verifies each node type appears in the React Flow canvas via `.react-flow__node-{kind}` class selectors.
2. **Workflow save** — clicks the top-bar Save button, verifies "Saved" in the top-bar status, then confirms via `list_workflows` IPC that the workflow was persisted with 7 nodes of all required types.
3. **Edge persistence** — adds 6 edges (start → agent → tool → router → memory → human_review → end chain) via `update_workflow` IPC, verifies via `get_workflow`. Edges are added via IPC rather than mouse drag-and-drop on React Flow handles because WebKitWebDriver mouse action reliability on small handle elements (~10px) is insufficient for CI stability.
4. **Workflow reload** — clicks the saved workflow's sidebar card, verifies the canvas renders 7 `.react-flow__node` elements and 6 `.react-flow__edge` elements.
5. **Sidebar verification** — verifies the workflow card exists via `data-testid` and displays the correct name.

### Replay flow spec (TEST-005)

`tests/e2e/specs/replay.spec.js` covers the replay timeline and event inspection flow:

1. **Setup: completed run** — creates a run via `create_run` IPC, starts it, waits for it to pause at the HumanReview node, then approves via `submit_human_review_decision` IPC so the run reaches `succeeded`. All setup is done via IPC, not UI, keeping it deterministic.
2. **Sidebar → run surface navigation** — clicks the demo workflow card to load run history, finds the completed run card, clicks it, and verifies the run surface opens showing that run.
3. **Run surface loads the completed run** — verifies the run strip shows `succeeded`, the event list is populated with `[role="option"]` items, and both the run graph and event detail panel are visible.
4. **Timeline scrubbing** — tests all scrubber controls (go-to-first, go-to-last, next, previous buttons via `aria-label`), verifies node-state overlays accumulate when scrubbing forward and revert when scrubbing backward.
5. **Event inspector** — verifies envelope pane (`ei-envelope`) shows event fields, payload pane (`ei-payload`) shows JSON content, clicking a `node.succeeded` event renders the node context pane (`ei-node-pane`), and scrubbing to a different event changes the envelope content.
6. **Event data integrity** — verifies UI event count matches IPC `list_events_for_run` count, run lifecycle events (started/paused/succeeded) are present, and all demo workflow nodes have lifecycle events.

### Failure handling spec (TEST-006)

`tests/e2e/specs/failure.spec.js` covers the failure-handling flow. It does **not** reuse the canonical demo workflow — the demo's Tool node runs `echo 'tool executed'`, which always succeeds. Instead the spec creates a dedicated minimal workflow via IPC:

- **Workflow creation** — `create_workflow` IPC with a fixed-ID `start → tool → end` graph (workflow_id `30000000-...-0001`). The Tool node's config is `{ "command": "exit 1" }` with `retry_policy.max_retries: 0`, so the node fails on its first attempt with no retry delay. The `tool → end` edge uses `condition_kind: "on_success"` and there is no `on_failure` edge, so `RouterEvaluator` returns `NoMatch` when the Tool node fails and the run coordinator fails the run (mirrors the `no_match_causes_run_failure` behavior in `crates/core-engine/src/execution/mod.rs`).
- **Run creation and run-surface navigation** — creates a run via `create_run` IPC (not started), opens it through the sidebar (workflow card → run card) so `RunPanel` mounts and registers its event listeners *before* starting the run (same ordering rationale as `review.spec.js` / TEST-004).
- **Run start and failure** — starts the run via IPC, polls `get_run` until `status === "failed"`, verifies the Tool node's event log contains `node.started` then `node.failed`, and verifies a `run.failed` event is recorded.
- **Failed node visual state** — polls the DOM (via `browser.waitUntil`, not a single render pass) for `.react-flow__node-tool.wf-node--failed` in the run graph, checks a `node.failed` event is visible in the event feed, and asserts the run strip `[data-testid="run-status"]` reads `failed`. Polling instead of a single assertion accounts for `node_status_changed` being a fire-and-forget Tauri push event (see WebKitWebDriver quirks below).

### WebKitWebDriver quirks

These are known behaviours in the WebKitGTK WebDriver used by tauri-driver on Linux:

1. **`element.getText()` can return an empty string** for elements whose text is rendered inside certain CSS layouts (e.g. `overflow: hidden`, flex containers). Use `browser.execute((el) => el.textContent.trim(), element)` as the reliable fallback:
   ```js
   const text = await browser.execute((el) => el.textContent.trim(), nameEl);
   expect(text.length).toBeGreaterThan(0);
   ```

2. **Tauri push events (`listen()`) are not reliably delivered** in WebKitWebDriver automation sessions. The Tauri event bridge emits fire-and-forget events; the `listen()` callback in a WebKitWebDriver-automated webview may never fire even when the backend has emitted the event. **Do not rely on push events in E2E specs.** Poll via IPC instead:
   ```js
   await pollUntil('get_run', { runId }, (r) => r?.status === 'paused', { timeoutMs: 20000 });
   ```
   `RunPanel` implements a 2-second polling fallback (`ipc.getRun` + `ipc.listEventsForRun`) precisely because push-event delivery cannot be relied upon in this environment. This fallback is production code, not a test-only workaround — it also handles cases where the browser tab is backgrounded or the event bridge is slow.

3. **`expect(element).toExist()` only checks DOM presence**, not visibility. An element can be in the DOM but outside the viewport with `getText()` returning empty. Scroll into view or use `textContent` via `browser.execute` when text content matters.

### Running E2E in the WSL2 sandbox

The full suite passes headed in the WSL2 sandbox (verified 2026-07-10, all 6 specs). Requirements:

1. **Native WebKitWebDriver** — `webkit2gtk-driver` is not installed and there is no sudo; extract it instead:
   `apt-get download webkit2gtk-driver && dpkg-deb -x webkit2gtk-driver_*.deb <dir>`, then
   `tauri-driver --native-driver <dir>/usr/bin/WebKitWebDriver`.
2. **Vite dev server on port 1420** — the plain `cargo build` debug binary loads `devUrl` (`http://localhost:1420`), not embedded assets. Without `cd apps/desktop && npm run dev` running, every spec fails with an empty title and no `#root` ("Could not connect to localhost"). (This also means the suite exercises the *current* frontend source, no rebuild needed.)
3. **Fresh app database** — delete `~/.local/share/com.agent-arcade.dev/agent-arcade.db` before a suite run. A stale seeded demo workflow (from an older `demo-workflow.ts`) makes agent nodes fail preparation, and `failure.spec.js` re-creates a fixed-ID workflow.
4. **Software-rendering env vars** — run both tauri-driver and wdio with
   `GDK_BACKEND=x11 WEBKIT_DISABLE_DMABUF_RENDERER=1 WEBKIT_DISABLE_COMPOSITING_MODE=1 LIBGL_ALWAYS_SOFTWARE=1`.

Then: `cd tests/e2e && npx wdio run wdio.conf.js`.

### Test workspace fixture

Dedicated workspace: `tests/e2e/fixtures/test-workspace/`

Never substitute a real project directory. The demo workflow's Tool node runs
`echo 'tool executed'` so no files in the workspace are read or written.

### Guidelines
- E2E tests are slow; run them in CI on PRs, not on every save
- Use a dedicated test workspace directory — never point E2E tests at a real project
- Assert against state that originates from the Rust engine, not UI-derived assumptions
- Keep E2E specs narrowly scoped to critical user paths; avoid testing every UI detail here
- Use `browser.executeAsync()` + `window.__TAURI_INTERNALS__.invoke()` for IPC in E2E tests

---

## 4. Quality gates for the critical integration path

Two mandatory gates must be satisfied before implementation of the engine and Tauri bridge can begin. Both are tracked as workboard tasks.

### QA-001 — Tauri IPC boundary contract (blocks TAURI-002, TAURI-003, TAURI-004)

Before writing any run-lifecycle Tauri command, define the full IPC surface in `docs/TAURI_IPC_CONTRACT.md`:
- every `invoke()` command name, argument struct, return type, and error type
- every `listen()` event name, payload shape, emitter function, and subscriber component
- Tauri 2.x error serialisation behaviour (`Result::Err` serialises as a plain string)

Mirror every interface in `apps/desktop/src/types/ipc.ts` and expose a typed `invokeTyped<T>()` helper. No component may call `invoke()` directly with an inline cast.

Any deviation between the Rust implementation and the contract is a **bug**, not a design choice. The contract is the source of truth.

### QA-002 — Engine test-first mandate (blocks ENGINE-003, ENGINE-004)

Before implementing `WorkflowValidator` (ENGINE-003) or `RunCoordinator` (ENGINE-004), commit failing unit tests to:
- `crates/core-engine/src/validator_tests.rs` — ≥ 8 cases covering valid/invalid/cycle/unreachable graphs
- `crates/core-engine/src/coordinator_tests.rs` — ≥ 8 cases covering state transitions, retry, pause/resume, cancellation

The tests define `ValidationError` and `StateTransitionError` enum variants that the rest of the system references. Use trait injection (not SQLite) for the event log in coordinator tests.

Acceptance: `cargo check -p core-engine` passes; tests compile but fail until ENGINE-003/004 provide implementations.

---

## 5. Testing the canonical demo workflow

The **Plan -> Execute Tool -> Critique -> Approve** workflow (see `examples/plan-execute-critique-approve/`) is the primary integration target.

Each test layer covers it differently:

| Layer | What to assert |
|---|---|
| Rust unit | Run state machine transitions through all four node types with mock adapters |
| Frontend | Live run view renders all four nodes with correct state badges |
| E2E | Full run completes with approve step triggered by user interaction |

---

## 6. CI guidance

The live CI pipeline is defined in `.github/workflows/ci.yml` and runs automatically on every push and PR to `main`.

| Job | Command | Notes |
|-----|---------|-------|
| Rust tests | `cargo test --workspace --exclude agent-arcade` | All unit tests across pure Rust crates |
| Frontend tests | `npm test -- --run` | Vitest single-run from `apps/desktop/` |

### Why `--exclude agent-arcade`

`apps/desktop/src-tauri` (`agent-arcade`) is a thin binary shell with no unit tests. Its `tauri::generate_context!()` macro reads `tauri.conf.json` at **compile time** and requires native system libraries (`libwebkit2gtk`, `libgtk-3`, etc.) to build. Excluding it keeps CI fast and dependency-free. All testable logic lives in the other crates.

### E2E in CI

E2E tests run as a separate `e2e` job, triggered only on pull requests. The job:
- Installs Tauri system dependencies (`libwebkit2gtk-4.1-dev`, etc.)
- Builds the Tauri debug binary via `cargo tauri build --debug`
- Installs `tauri-driver` via `cargo install tauri-driver`
- Runs WebdriverIO tests under `xvfb-run` for a virtual display

```
cargo test --workspace --exclude agent-arcade   # unit — always, fast
npm test -- --run                               # component — always, fast
tauri-driver + wdio                             # E2E — PR only, requires binary
```

E2E test dependencies are declared in `tests/e2e/package.json` and specs live in `tests/e2e/specs/`. The CI job starts `tauri-driver` in the background before invoking `npm test`.

---

## 7. File locations

```text
agent-arcade/
  crates/
    workflow-model/src/tests/
    event-model/src/tests/
    core-engine/src/tests/
    runtime-adapters/src/tests/
    persistence/src/tests/
  apps/desktop/
    src/__tests__/           # component and hook tests
    src/__mocks__/           # Tauri API mocks
  tests/
    e2e/
      specs/
      wdio.conf.js
```

---

## 8. Legacy visual overhaul verification (DEC-013)

This section applies only to the existing app during migration. The replacement
UI follows DEC-015 and the target matrix above; it must not inherit the old art
or fixed canvas/panel layout as a design requirement.

The game-forward workspace requires visual verification in addition to component
assertions. For substantial frontend changes:

- capture design mode at 1280x720, 1440x900, and 1920x1080
- capture a live or fixture-backed run at the tail and at a scrubbed event
- check the waiting-review, failed, empty-library, and missing-art fallback states
  when the available fixture supports them
- confirm that the canvas, context panel, and activity deck do not overlap and
  that controls remain usable at the smallest supported size
- verify keyboard focus and `prefers-reduced-motion`
- confirm every runtime image request returns successfully and that intrinsic
  dimensions prevent layout shift
- assert animated nodes share the singleton clock, advance through valid frame
  indices, and hold deterministic frames for paused and terminal states

The final gate remains the frontend unit suite, production build, and headed E2E
suite. Screenshots are inspection artifacts and do not replace behavioral tests.

## 9. What is not tested here

- **Plugin adapters** — out of scope for v1
- **Cloud/sync behavior** — out of scope for v1
- **Automated pixel-diff regression** — manual headed screenshot inspection is the
  current visual gate

## Isolated Windows renderer study (2026-10-27)

`experiments/renderer-lab/` is a separate Cargo/npm experiment, not a production
workspace member or a substitute for the Rust/frontend/E2E suites above.
From that directory, `npm.cmd ci`, `node scripts/author-atlas.mjs`,
`node --test scripts/fixture.test.mjs`, then `node scripts/capture.mjs` run the
browser study. Capture always uses Playwright with `headless: true` and installed
Edge, a loopback-only static server, and no visible fallback. Run
`node scripts/review.mjs` afterward to build the local screenshot gallery/review.

The fixture tests cover path obstruction, explicit recorded outcomes, stale
contact, interruption, reduced motion, seek reconstruction and terminal evidence.
Browser checks cover actual controls/selection, 12 registered atlas cells, six
sampling timestamps with exact canvas parity, static stale/reduced-motion poses,
three desktop viewports and emulated DPR 1.25/1.5. The latter is not physical
Windows DPI/input verification. Timing JSON states the browser/GPU environment,
warm-up/sample counts and main-thread/heap measurement limits.

Portable MSVC/SDK installation succeeded under the user account, but native
Cargo helper execution returns OS error 5. Do not treat the Rust tests, Macroquad
window or Tauri/WebView2 path as passing. No security policy was changed. See the
experiment README for the native commands to retry after execution permission is
resolved through the machine's approved support path. Keep generated screenshot
and measurement artifacts for review without inferring production support.

### Expanded renderer/asset/CLI experiment

The first Windows-only study above is historical. The current commands and
matrix are in `experiments/renderer-lab/README.md` and `PRODUCT_VERDICT.md`.
The crate now also tests native Linux Macroquad and a shared Rust/WASM sampler.
Actual WebKitGTK and the existing Linux Tauri shell run under private Xvfb with
isolated application data; no visible desktop fallback is allowed.

Run the experiment's four Node test files (`fixture`, `atlas-contract`, `wasm`,
`session`) on Windows/Linux, and `run-linux.sh core` for the nine Rust cases.
`integration-proof.mjs` verifies six exact packed/unpacked canvas comparisons and
focus/list presentation. `cli-viewer-proof.mjs` drives a real headless browser
from a bounded CLI fixture service through detach/reconnect/explicit completion.
`image-conformance.mjs` records opaque atlas-pixel correctness, including the
known failing Pixi/WebKit/software configuration; its expected-failure diagnostic
must not become a product release pass. `product-review.mjs` writes the verdict
and curated gallery from retained evidence.

The shared WASM module and registered PNG exports are small retained runtime test
assets. Artist-editable `.aseprite` files export through LibreSprite batch mode;
array/hash JSON, trim offsets, unequal durations and invalid metadata are checked.
Native Windows helpers still fail with OS error 5. Linux WSL/software checks are
separate from hardware/physical DPI/input and production installer qualification.
No real assistant, repository command or production recorder protocol is invoked.

`pixi-canvas-proof.mjs` exercises the pinned 8.22 Canvas backend, real packed
exports, six exact packed/unpacked frame comparisons and repeated timing cases.
`cli-viewer-proof.mjs --pixi-canvas` and `tauri-proof.mjs --pixi-canvas` cover the
recommended library/backend path. `image-conformance.mjs` distinguishes passing
Pixi Canvas configurations from the observed failing Pixi WebGL/WebKit setup.
Prefer versioned package/API inspection over the stale Canvas-coming-soon text
in the general Pixi web guide; the result changes the package recommendation.

### UX-900 concept review

Use the [Cedar Index studies](../assets/concepts/ux-900/README.md) as a visual
reference for the next viewer tests. Check the reported handoff, Check failure,
unknown owner contact, review, replay and mock status in both clients. Verify
that signs remain readable with 48 px logical characters and that a glyph-free
80×24 output view retains the session, action and capture labels.

The design pass checks PNG alpha, visible scene-scale cues and the terminal
frame dimensions. Separate native Windows and Linux tests verify real input
and display behavior during client implementation.

### UI-RUN-902 registered handoff

From `experiments/renderer-lab/`, run the non-rendering checks:

```sh
CARGO_BUILD_JOBS=4 cargo test --features native
python3 scripts/check-ux900-atlas.py
timeout 60 node --max-old-space-size=768 --test scripts/handoff.test.mjs
```

The Rust cases cover support-sole continuity, facing and contact offsets,
paired timing and paper ownership, seeks, stale contact and reconnection,
cancellation, superseding reports, reduced motion, terminal cue text and
immediate recorded outcomes. Macroquad checks frame rectangles without opening
a window. The atlas check reads the actual PNG. The Node test checks WASM
frames against the manifest and exported timings, and asserts actor cues,
replay mode and reduced motion at the 12 shot times and cue changes at
observation boundaries. For native/WASM parity, export the fixture snapshots
and pass their path to the same Node test:

```sh
handoff_snapshots=$(mktemp)
CARGO_BUILD_JOBS=4 cargo run --quiet --bin handoff-fixture > "$handoff_snapshots" &&
  HANDOFF_NATIVE_SNAPSHOTS="$handoff_snapshots" timeout 60 node --max-old-space-size=768 --test scripts/handoff.test.mjs
rm -f "$handoff_snapshots"
```

Browser evidence for the cues was recaptured on 2026-12-08 (12 shots, Node driver
peak RSS about 175 MB under the 2 GB cap). To recapture, after `npm ci` and
`node scripts/prepare-assets.mjs` in the lab, use the memory-limited command:

```sh
systemd-run --user --scope -p MemoryMax=2G node scripts/screenshot-handoff.mjs
```

Review the 12 PNGs under `evidence/ux-900-handoff/` for walking-foot
continuity, facing and paper alignment. Check the replay frame, grey S-01
with `?`, muted W-02 with `×`, W-02 with `NEW`, and the reduced-motion
plate with static end poses. Check each against the text in the inspector.
The fixed cursor times are in the [lab shot index](../experiments/renderer-lab/README.md#cedar-index-handoff-ui-run-902).
Chrome evidence covers this browser fixture,
while new Tauri/webview and native Windows execution checks remain open.
