# Decisions

**Current direction:** DEC-014 (2026-10-27) supersedes desktop-first execution,
future-only CLI distribution, mandatory RPG visuals, and desktop-required Claude
sessions as product requirements. Earlier records remain historical; existing
code and APIs are not migrated by this documentation change. DEC-015 refines the
visual direction to a fresh pixel-character workspace and retires all existing
RPG and older city/pigeon art as replacement-UI design inputs.

## Accepted decisions

### 2026-03-07 — Local-first product
The application is local-first for v1. No cloud-first architecture.

### 2026-03-07 — Desktop shell
The product will be built as a Tauri desktop app.

### 2026-03-07 — Core language
Rust is the core implementation language for engine/state/persistence.

### 2026-03-07 — Frontend approach
Use React + TypeScript inside Tauri rather than a Rust-only UI stack.

### 2026-03-07 — Primary v1 use case
Primary use case is workflow design wrapped in a fun interface, then live monitoring/replay of actual runs.

### 2026-03-07 — Execution target
First execution target is a CLI wrapper model operating in a selected local workspace/repository.

### 2026-03-07 — Task practicality
The tool must be practical for developing/coding in the repository or project that the agents are initialized in.

### 2026-03-07 — Human intervention
Support pause/review/approve/reject/retry/edit flows in v1.

### 2026-03-07 — Shell commands
Arbitrary shell commands are allowed in v1, with explicit logging and visibility.

### 2026-03-07 — File mutation policy
Raw write commands are allowed in v1, though Git-aware or patch-aware approaches are preferred where possible.

### 2026-03-07 — Orchestration scope
Do not include unconstrained orchestrator-agent instances in v1.

### 2026-03-07 — UX direction
2D mission-control / strategy HUD aesthetic. Practicality and debugging clarity outrank pure visual novelty.

### 2026-03-07 — Testing stack
Playwright cannot drive Tauri's native webview (WebView2/WKWebView/WebKitGTK). E2E testing uses `tauri-driver` + WebdriverIO instead. Frontend component tests use Vitest + React Testing Library with mocked `@tauri-apps/api`. Rust layers use `cargo test`. See [`docs/TESTING.md`](TESTING.md).

### 2026-03-07 — Distribution strategy
Distribute as native OS installers via GitHub Releases (`.dmg`, `.msi`, `.AppImage`). Also publish package manager formulae/manifests (Homebrew, winget, AUR) as early as possible — this is a trust signal and reduces install friction to a single command. Do not distribute the GUI app via npm; npm is inappropriate for a native binary + webview app. A future headless CLI companion (`agent-arcade-cli`) could be distributed via npm but is out of scope for v1. The Rust core crate architecture already supports this without structural changes.

### 2026-03-07 — Developer-first UX philosophy
The target user is a technical developer. The product must feel like it was built by developers for developers. Do not sand off technical edges in pursuit of consumer-grade polish. Keyboard-driven workflows, readable config files, and visible system state are higher priorities than visual smoothness. The setup-to-wow moment — watching a real workflow run against your own repo and replaying it — must be reachable in under 2 minutes from install. The demo workflow (`plan-execute-critique-approve`) must be the first thing a user can run, not a tutorial they have to complete first.

### 2026-03-07 — Workflow JSON schema versioning strategy (DEC-001)

**Context:** `WorkflowDefinition` had a single `version: u32` field with no documented meaning. It was being used by the persistence layer as a user revision counter (incrementing on save), but could also have been interpreted as a schema format version.

**Decision:** Two separate fields:
- `schema_version: u32` — set by the application, never by the user. Tracks the JSON format version. `CURRENT_SCHEMA_VERSION = 1`. Must be incremented whenever the schema changes in a backward-incompatible way, and a corresponding migration arm added to `workflow_model::workflow::migrate()`.
- `version: u32` — user-controlled revision counter. Incremented by the application each time the user saves a new revision of the same workflow. Used by the persistence layer as a row key in `workflow_versions`.

**Migration policy:** On load, call `migrate(wf)`. The function steps `schema_version` from the stored value to `CURRENT_SCHEMA_VERSION` one increment at a time, applying the appropriate transform in each `match` arm. This makes migrations composable and deterministic.

**Example v1 → v2 migration scenario:** If a future schema v2 adds a top-level `tags` array, the migrator sets `tags: []` on documents that lack it, then bumps `schema_version` to 2.

**Alternatives considered:**
- Single field (ambiguous — rejected; conflates schema format with user revision history)
- Semver string for schema_version (expressive but unnecessary complexity for a local-first tool with a simple u32 increment policy)
- User controls schema_version (rejected; users should not touch format metadata)

**Tradeoffs:** Adds one required field to the schema. Minor breaking change during v1 development, but no deployed users exist yet so cost is zero.

**Unblocks:** FOUND-003, MODEL-005.

### 2026-03-07 — CI pipeline scope: exclude src-tauri from cargo test

**Context:** Adding a CI pipeline required deciding which crates to include in `cargo test --workspace`.

**Decision:** Exclude `apps/desktop/src-tauri` (`agent-arcade`) from the workspace test run using `--exclude agent-arcade`. The CI `rust` job runs `cargo test --workspace --exclude agent-arcade`.

**Rationale:** The `src-tauri` crate is a thin binary shell — it wires up the Tauri window and IPC routes. It has no unit tests. Its `tauri::generate_context!()` macro reads `tauri.conf.json` at compile time and requires native system libraries (`libwebkit2gtk`, `libgtk-3`, etc.) to compile on Linux. Including it would add a heavy system-deps install step to every CI run with no test coverage gain. All testable business logic lives in the other crates.

**Alternatives considered:**
- Include `src-tauri` with system deps installed — adds ~2–3 min to every CI run for zero additional test coverage
- Separate CI job for Tauri compilation check only — viable but premature; can be added when the crate has meaningful logic worth validating

**Follow-up:** When E2E tests are added (TEST-001), a separate CI job will compile the full Tauri binary with system deps and run `tauri-driver` + WebdriverIO against it. That job will run on PR only, not on every push.

### 2026-03-08 — Contract-first IPC boundary (QA-001)

**Context:** The Tauri bridge between Rust commands and TypeScript consumers is the hardest boundary to catch at compile time. Field renames or type changes in Rust produce silent `unknown` values on the TypeScript side. With TAURI-002, TAURI-003, and TAURI-004 forming the entire run-lifecycle surface, implementing them without a prior contract creates high drift risk across multiple agent sessions.

**Decision:** Before any run-lifecycle or event-bridge Tauri command is implemented, produce:
1. `docs/TAURI_IPC_CONTRACT.md` — the canonical specification of every `invoke()` command (name, arg struct, return type, error type) and every `listen()` event (name, payload, emitter, subscriber).
2. `apps/desktop/src/types/ipc.ts` — TypeScript interfaces mirroring the contract, plus a typed `invokeTyped<T>()` wrapper.

No component may call `invoke()` with an inline `unknown` cast. Any deviation between implementation and contract is a bug.

**Alternatives considered:**
- Generate TypeScript bindings from Rust types via `ts-rs` or `specta` — viable long-term but adds build complexity and a codegen step in v1 before the contract surface is even settled.
- Runtime validation (Zod) at the boundary — useful defence-in-depth but does not replace a declared contract.

**Tradeoffs:** Adds one mandatory design task before implementation. Cost is low (< 1 session); benefit is that all three TAURI tasks implement against a shared specification rather than diverging independently.

**Blocks:** TAURI-002, TAURI-003, TAURI-004. See workboard task **QA-001**.

---

### 2026-03-08 — Test-first mandate for engine validator and coordinator (QA-002)

**Context:** The workflow validator (ENGINE-003) and run coordinator (ENGINE-004) are the most load-bearing Rust components. They define the error vocabulary (`ValidationError`, `StateTransitionError`) and state transition contracts that the entire system references. Implementing them without prior executable specifications risks silent assumption drift across agent sessions.

**Decision:** Before ENGINE-003 or ENGINE-004 implementation begins, commit failing unit tests to:
- `crates/core-engine/src/validator_tests.rs` (≥ 8 cases: valid graph, missing start/end, cycle, orphan node, invalid edge reference)
- `crates/core-engine/src/coordinator_tests.rs` (≥ 8 cases: state transitions, retry, pause/resume, cancel, human review gate)

The `ValidationError` and `StateTransitionError` enum variants are declared in these test files and become the canonical error types. Coordinator tests use trait injection for the event log — no SQLite in unit tests.

**Alternatives considered:**
- Write tests after implementation (standard TDD inversion) — rejected for this project because multiple agents implement tasks across sessions. Without prior tests as a contract, each session can independently diverge.
- Rely on ENGINE-008 (unit test task) to cover this retroactively — rejected; by that point the error vocabulary and state transition semantics are already locked in by prior implementations.

**Tradeoffs:** Adds one mandatory test-authoring task before implementation. The tests are expected to fail until ENGINE-003/004 are implemented — that is the intended state.

**Blocks:** ENGINE-003, ENGINE-004. See workboard task **QA-002**.

---

### 2026-03-08 — Unreachable node policy (QA-002)

**Context:** The workflow validator (ENGINE-003) must decide whether a node that exists in the node list but cannot be reached from the Start node via forward edges is a hard error or a warning. This decision affects the `ValidationError` vocabulary and the test contract.

**Decision:** Unreachable nodes are a **hard validation error** in v1. `WorkflowValidator::validate()` must return `ValidationError::UnreachableNode { node_id }` for each node that is unreachable from the Start node. The run will not proceed to execution.

**Rationale:**
- Unreachable nodes indicate a workflow design mistake (a disconnected subgraph or a forgotten edge). Silently ignoring them hides bugs and produces confusing run traces where nodes never execute but are never reported as skipped.
- In v1, where the graph is small and developer-facing, strict validation is more helpful than permissive warnings.
- The replay/debugging goals of the project require that every node has a clear status in every run. A node that can never be queued has no valid lifecycle.

**Alternatives considered:**
- Emit a warning (non-fatal) and allow the run to proceed — rejected for v1 because it produces confusion in the live run view (nodes stuck in Draft state with no explanation).
- Skip validation and detect unreachable nodes at runtime (they simply never get queued) — rejected because silent omission violates the explicitness principle (CLAUDE.md Rule D).

**Tradeoffs:** Developers must explicitly remove or connect all nodes before a run can start. This is a minor authoring friction but prevents runtime ambiguity.

**Follow-up:** If bounded loop support is added in v1.1, the validator must be updated to handle back-edges correctly so loop nodes are not incorrectly flagged as unreachable.

---

### 2026-03-08 — Agent CLI node output strategy (DEC-005)

**Context:** Agent nodes execute external CLI tools (e.g. `claude-code`, `aider`, custom scripts) and must make their output available to downstream nodes via run-scoped memory. Three options were considered:
1. Require structured JSON on stdout from the agent CLI
2. Capture raw text and pass it as-is
3. Use a configurable per-node output parsing strategy

**Decision:** Configurable output mode per `AgentNodeConfig`, defaulting to `raw`.

The `AgentNodeConfig` struct includes an `output_mode` field with three variants:
- `Raw` (default) — capture full stdout as a string; `AdapterOutput.output` is `{"raw": "<stdout>"}`. Works with any CLI.
- `JsonStdout` — parse the entire stdout as a JSON value; fail the node if stdout is not valid JSON.
- `JsonLastLine` — parse only the last non-empty line of stdout as JSON; fail the node if that line is not valid JSON. Supports a common agent CLI convention of emitting a structured summary line at the end of a verbose run.

The raw stdout is always captured in `AdapterOutput.stdout` regardless of `output_mode`. The `output_mode` only affects what goes into `AdapterOutput.output` (the structured value that downstream nodes and memory writes consume).

**Rationale:**
- Most real agent CLIs (`claude-code`, `aider`, shell scripts) emit natural-language output or diffs — not JSON. Requiring Option 1 globally would break compatibility with the entire target ecosystem.
- Option 2 (raw-only) is compatible but forces every downstream Router or Memory node to treat agent output as an opaque blob, with no path to structured data even when the agent can provide it.
- Option 3 preserves compatibility (default is `raw`) while enabling structured workflows where the agent CLI does emit parseable output. The `JsonLastLine` mode is a practical accommodation of a common pattern (agent emits verbose reasoning, then a final JSON summary line).

**Alternatives considered:**
- Require JSON on stdout globally — rejected; breaks all standard agent CLIs.
- Raw-only forever — rejected; forecloses structured workflows for CLIs that can produce structured output.
- Full regex/jq extraction — viable but over-engineered for v1. Can be added in v1.1 as a fourth mode without breaking the existing enum.

**Tradeoffs:**
- Adds one enum field to `AgentNodeConfig`. Minimal schema complexity.
- Nodes using `JsonStdout` or `JsonLastLine` will fail if the CLI does not honour the contract — this is intentional. Developers configuring these modes are opting in to a stricter contract.
- `Raw` default means existing tool configurations never break.

**Unblocks:** MODEL-005 (`AgentNodeConfig` struct), ADAPT-003 (agent CLI adapter output handling).

---

---

## ADR: NodeConfig is a typed enum — never treat it as a JSON map

**Context:** `NodeDefinition.config` was originally a raw `serde_json::Value`. It was refactored to `NodeConfig`, a strongly-typed enum discriminated by `node_type`. The `CliAdapter` continued calling `.get("command")` as if `config` were still a JSON map, causing a compile error (`E0599: no method named 'get' found for enum NodeConfig`). A follow-up fix corrected `CliAdapter::extract_command` and the primary test constructor but missed two additional failure sites, producing a second round of CI failures (`E0308: mismatched types`):
1. A test body that *mutated* a node's config field after construction (`node.config = serde_json::Value::Null`).
2. `NodeDefinition` test helper functions in other crates (`mock/mod.rs`, `core-engine/src/validator_tests.rs`) that were not updated.

**Decision:** All code that reads or writes `node.config` must use the `NodeConfig` enum — no `serde_json::Value` assignment or method call is valid anywhere on that field.

**Rule for future adapters and engine code:**
- To read tool config: `match &node.config { NodeConfig::Tool(cfg) => cfg.command.clone(), _ => Err(...) }`
- To read agent config: `match &node.config { NodeConfig::Agent(cfg) => &cfg.prompt, _ => Err(...) }`
- Never call `.get(...)`, `.as_str()`, or any `serde_json::Value` method on `NodeConfig`.

**Rule for test code — covers all three failure patterns:**
1. **Constructors:** use typed variants, e.g. `NodeConfig::Tool(ToolNodeConfig { command: "echo test".into(), shell: None, timeout_ms: None })`, not `serde_json::json!({"command": ...})` or `serde_json::Value::Null`.
2. **Post-construction mutation:** assigning `node.config = serde_json::Value::Null` to simulate a bad config is not valid. Use a mismatched variant instead, e.g. `node.config = NodeConfig::Start(StartNodeConfig {})` on a Tool node.
3. **Cross-crate helpers:** when `NodeDefinition` is constructed in test helpers across multiple crates (`runtime-adapters`, `core-engine`, etc.), every helper must be updated — not just the one in the crate where the type change originates.

**Search guidance:** when changing any field type on `NodeDefinition`, run a workspace-wide search for the field name (`config:`) in test modules across all crates before declaring the fix complete.

**Tradeoffs:** Slightly more verbose match arms vs. the old map lookup, but compile-time safety eliminates the entire class of "wrong field name" bugs.

---

### 2026-03-08 — Tauri build scaffolding requirements

**Context:** When `cargo build -p agent-arcade` was first attempted on a fresh Linux (WSL2) environment, it failed in three separate stages. These are not code bugs — they are scaffolding gaps in the initial project setup.

**Required conditions for `cargo build -p agent-arcade` to succeed on Linux:**

1. **System libraries** — GTK3/WebKit2GTK native libs must be installed via apt. One-time install per machine:
   ```bash
   sudo apt-get install -y libwebkit2gtk-4.1-dev libgtk-3-dev \
     libayatana-appindicator3-dev librsvg2-dev libsoup-3.0-dev
   ```

2. **`build.rs`** — must exist at `apps/desktop/src-tauri/build.rs` containing `tauri_build::build()`. Without it, `tauri::generate_context!()` cannot set `OUT_DIR` and fails with "OUT_DIR env var is not set".

3. **`icons/icon.png`** — must exist at `apps/desktop/src-tauri/icons/icon.png` as a valid RGBA PNG. `tauri_build::build()` reads it at compile time. Any other format (RGB, palette) causes a compile-time panic.

4. **`apps/desktop/dist/`** — must exist (can be empty) as `tauri.conf.json` points `frontendDist` to `../dist`. Without it, `generate_context!()` panics with "path doesn't exist".

5. **`tauri.conf.json` bundle target** — `"targets"` must be one of the documented enum values (`"all"`, `"deb"`, `"appimage"`, etc.). `"none"` is not valid even when `"active": false`. Use `"all"` with `"active": false` to disable bundling without a compile error.

6. **`chrono` in `Cargo.toml`** — `apps/desktop/src-tauri/Cargo.toml` must explicitly depend on `chrono = { workspace = true }` since `commands/mod.rs` uses `chrono::Utc` for timestamping run status updates.

**Note:** The `agent-arcade` crate is excluded from CI `cargo test --workspace` (see decision above) precisely because of items 1–4. These scaffolding requirements only matter when building the full Tauri binary, not when running the engine/persistence/model unit tests.

---

### 2026-03-19 — Tauri 2.x IPC argument casing: camelCase from JavaScript

**Context:** Tauri 2.x `#[tauri::command]` applies `rename_all = "camelCase"` when deserializing arguments from JavaScript. This means `invoke("create_run", { workflow_id: ..., workspace_root: ... })` silently fails — the Rust handler receives `None` for all fields. The correct call is `invoke("create_run", { workflowId: ..., workspaceRoot: ... })`.

This was not obvious because:
- The Rust struct fields keep their snake_case names
- Tauri does not emit a warning or error when a camelCase key has no matching field — it just uses the default value (`None`/`""`)
- The IPC contract doc used snake_case TypeScript interfaces (now corrected)

**Decision:** All TypeScript call sites must send camelCase argument keys. The `apps/desktop/src/types/ipc.ts` interfaces are the canonical source — they are defined with camelCase keys. The `TAURI_IPC_CONTRACT.md` TypeScript arg interfaces have been corrected to reflect this.

**Rule:** When adding a new `#[tauri::command]`, verify that the TypeScript call site uses camelCase for every arg key. Never test with the Rust struct field names directly from JS.

---

### 2026-03-19 — LiveRunView polling fallback for Tauri push events

**Context:** Tauri push events (`listen()`) are emitted as fire-and-forget by the Rust backend. In normal app usage they arrive within milliseconds. In WebKitWebDriver automation (the E2E test environment on Linux), the `listen()` callback in the frontend may never fire even when the backend has emitted the event — this is a WebKitWebDriver limitation, not a Tauri bug.

This caused `HumanReviewPanel` to never appear in E2E tests even though the run correctly paused: the `human_review_requested` Tauri event was emitted by the backend, stored in the DB, but the `listen()` callback in `LiveRunView` was not called.

**Decision:** `LiveRunView` adds a 2-second polling interval (`useEffect` with `setInterval`) that:
1. Calls `ipc.getRun({ runId })` to sync run status
2. When status is `"paused"` and no `reviewRequest` is set, calls `ipc.listEventsForRun` to find a `review.required` event and reconstruct the review panel payload
3. Uses `setReviewRequest(prev => prev ? prev : newValue)` to avoid overwriting state already set by the push-event path

This is production code, not a test workaround. The polling fallback also handles: tabs that were backgrounded during a run, slow event-bridge delivery on lower-end hardware, and any future environment where push events are unreliable.

**Tradeoffs:** Adds 2 IPC round-trips every 2 seconds while a run is active. Negligible in practice (SQLite reads are fast and local). The polling stops when the run is terminal.

**Alternatives considered:**
- Increasing the subscribe-then-start pause in E2E tests — tried up to 4s; push events still not delivered in WebKitWebDriver
- Buffering events in the backend and replaying on subscribe — would require persistent event queues per subscriber; over-engineered for v1
- Accepting the gap for E2E only and relying on push events in prod — rejected; the same failure mode can occur when a tab is hidden during a long run

---

### 2026-03-19 — Demo workflow Agent nodes require an explicit `command` field

**Context:** `AgentCliAdapter` requires either a `command` or `provider_hint` in the agent node config. Without a `command` field, the adapter throws `PreparationFailed` and the run fails before reaching the HumanReview node. The demo workflow embedded in `apps/desktop/src/data/demo-workflow.ts` originally had no `command` field on the Plan and Critique nodes.

**Decision:** All demo workflow Agent nodes have `"command": "true"` in their config. The `true` shell command exits immediately with code 0, making agent nodes behave like stubs during demo/test runs while satisfying the adapter's preparation check. The workflow JSON file at `examples/plan-execute-critique-approve/workflow.json` was also updated for consistency, though the app reads from `demo-workflow.ts`, not the file.

**Important:** When `demo-workflow.ts` is changed, the SQLite DB must be deleted so `useFirstRun` re-seeds the workflow on next launch: `rm -f ~/.local/share/com.agent-arcade.dev/agent-arcade.db`.

---

### 2026-03-23 — Provider/model selection strategy for agent nodes (DEC-006)

**Context:** `AgentNodeConfig` has a free-form `provider_hint: Option<String>` used as a CLI command fallback and event metadata label. Users need a structured way to choose an LLM provider (Claude Code, OpenAI Codex, Gemini CLI, etc.) and model (claude-sonnet-4-6, o4-mini, etc.) from the node inspector UI. Three approaches were considered:

1. Add a `ProviderKind` Rust enum to the serialized schema.
2. Combine provider and model into a single encoded string (e.g. `"claude:claude-sonnet-4-6"`).
3. Add a separate `model: Option<String>` field; keep provider registry as static constants outside the schema.

**Decision:** Option 3.

- Add `model: Option<String>` to `AgentNodeConfig` with `#[serde(skip_serializing_if = "Option::is_none")]`. No `schema_version` bump needed — additive optional field, backward-compatible by existing DEC-001 policy.
- Provider registry (known providers, curated model lists, CLI base commands and model flags) lives as a private constant in `crates/runtime-adapters/src/agent.rs` and mirrored as a TypeScript constant in `apps/desktop/src/types/providers.ts`. It is not part of the serialized schema.
- No Tauri IPC command for listing providers — static data requires no round-trip.
- `provider_hint` retains its current role as the provider key (e.g. `"claude"`, `"openai"`). The runtime adapter resolves the final CLI command from `provider_hint` + `model`.

**Alternatives considered:**
- `ProviderKind` enum in schema — rejected: provider lists change without engine involvement; registries should not be serialized schema.
- Combined string encoding — rejected: requires parsing at every use site, complicates UI state.
- Tauri IPC for provider list — rejected: unnecessary IPC overhead for purely static data.

**Tradeoffs:** Both the Rust adapter constant and the TypeScript constants file must be updated together when a new provider is added. Accepted: the coupling is explicit and co-located.

**Blocks:** MODEL-008 (done), ADAPT-005 (done — `PROVIDER_REGISTRY` implemented in `crates/runtime-adapters/src/agent.rs`; see ARCHITECTURE.md §8), UI-BLD-008 (done — `KNOWN_PROVIDERS` implemented in `apps/desktop/src/types/providers.ts`, wired into the Agent config form in `NodeInspector.tsx`).

**UI-BLD-008 implementation note:** The TypeScript mirror (`providers.ts`) additionally carries curated `models: ModelSpec[]` per provider for the dropdown UI — the Rust `PROVIDER_REGISTRY` only needs `(base_command, model_flag)` to resolve the CLI invocation and does not need a curated model list. The `Custom Command` provider (`id: "custom"`) has an empty `models` array; selecting it hides the model dropdown entirely and reveals a raw `command` text input instead, per the NodeInspector agent form behavior documented in DESIGN_SPEC.md §4.1.

---

### 2026-03-23 — Defer bounded loop edges to v1.1 (DEC-002)

**Context:** `ConditionKind` currently has four variants: `Always`, `OnSuccess`, `OnFailure`, `Expression`. Bounded loop edges would require a new variant (e.g. `Loop { max_iterations: u32, condition: String }`) plus significant changes to the validator, scheduler, runtime state, and replay system. Per AGENTS.md Rule E, bounded loop support is explicitly optional in v1 — allowed "only if explicitly modeled."

**Decision:** Defer bounded loop edges to v1.1. The `ConditionKind` enum is stable at four variants for v1.

**Rationale:**

1. **Scheduler complexity.** The current executor assumes DAG traversal (topological ordering). Loop back-edges break this assumption. The validator would need to distinguish intentional loop edges from error cycles — currently any cycle is a hard validation error (per the unreachable-node/cycle-detection decision in QA-002). Retrofitting this distinction is non-trivial.

2. **Runtime state overhead.** Loops require per-edge iteration counters tracked in the `RunInstance` or a new `LoopState` structure. These counters must be persisted, emitted as events, and correctly restored during replay. This is new state machinery with no existing foundation.

3. **Replay complexity.** A node that executes multiple times in a loop needs distinct `NodeSnapshot` entries per iteration. The replay timeline must display iterations as a group, not as separate unrelated executions. This affects the replay UI, event model, and persistence layer.

4. **Bounded retries already cover the most common case.** `RetryPolicy` (already implemented per node) handles "try again on failure" — the single most requested loop-like pattern in agent workflows. True graph loops (re-run a subgraph based on an output condition) are a distinct, more complex feature.

5. **v1 scope is already large.** Builder, live run, replay, persistence, human review, CLI adapters, and the demo workflow are all in scope. Adding loops would delay the core v1 deliverables for a feature that Rule E marks as optional.

**v1.1 implementation sketch (non-binding):**
- Add `ConditionKind::Loop { max_iterations: u32, condition: Option<String> }` — condition is an expression evaluated against the source node's output; if omitted, loops unconditionally up to `max_iterations`.
- Validator: allow back-edges only when they carry a `Loop` condition kind. Other back-edges remain hard errors.
- Scheduler: track `loop_iteration: HashMap<EdgeId, u32>` in `RunInstance`. Increment on each traversal; terminate when `max_iterations` is reached or condition evaluates to false.
- Events: emit `loop.iteration` and `loop.terminated` events.
- Replay: group loop iterations in the timeline view.
- Guardrails: emit `guardrail.warning` when a loop reaches 80% of `max_iterations`.

**Alternatives considered:**
- Include in v1 — rejected: adds 3–4 tasks of scheduler/validator/replay work for an optional feature. Delays core v1 delivery.
- Support loops as a node type instead of an edge kind — rejected: loops are a routing concern (edge semantics), not a computation concern (node semantics). A "loop node" would duplicate the router's responsibility.
- Simulate loops by chaining duplicate node sequences — viable workaround for v1 users who need loop-like behavior with a known small iteration count. Not elegant, but sufficient until v1.1.

**Tradeoffs:** v1 workflows cannot express "re-run this subgraph until a condition is met." Users must use bounded retries (per-node) or manually duplicate node sequences. This is an acceptable limitation given v1's scope.

**Unblocks:** Confirms `ConditionKind` is stable for v1 — no further schema changes needed for edge conditions.

---

### 2026-03-23 — Custom output panel over terminal emulator (DEC-004)

**Context:** The Live Run View needs a command output panel (DESIGN_SPEC §9). Two approaches: (1) embed xterm.js for full VT100/ANSI terminal support, or (2) build a custom styled `<div>`/`<pre>` panel with ANSI color rendering via a lightweight library.

**Decision:** Option 2 — custom styled output panel with ANSI color rendering via `anser`.

**Rationale:**

1. **Design spec alignment.** DESIGN_SPEC §9 states: "Terminal output should be a panel within the app, not the whole experience." xterm.js renders a standalone terminal canvas that fights the mission-control theme and competes visually with the graph, event feed, and inspector.

2. **Event association.** The event-first architecture (Rule B) requires output chunks to be linked to their originating node and event. A custom panel renders output per-event as React components with click-through to the event inspector. xterm.js has no concept of event-associated output regions.

3. **Captured strings, not live streams.** Per DEC-005, agent/tool output is captured as complete strings by the CLI adapter. The output arrives at the UI as `stdout`/`stderr` fields on `CommandExecutionCompleted` events — not as a live PTY stream. xterm.js's core value (interactive terminal emulation) is wasted on post-hoc string rendering.

4. **Styling consistency.** xterm.js uses a `<canvas>` renderer with its own font metrics and color palette. Matching the mission-control CSS variables (`--color-bg`, `--color-surface`, `--glow-accent`) requires fighting the library. A custom panel inherits the design system natively.

5. **Required panel features.** stdout/stderr separation, timestamps, collapse/expand, copy/select, and node-event backlinks are all trivial in React components. Retrofitting these onto xterm.js requires custom addons or wrapping the terminal in React scaffolding that duplicates most of what a custom panel already is.

**ANSI color rendering approach:**
- Add `anser` (npm package, ~10KB, MIT license) to render ANSI SGR escape codes (colors, bold, underline, dim, inverse) as HTML `<span>` elements with inline styles or CSS classes.
- Strip non-SGR escape sequences (cursor movement, screen clear, etc.) — these are irrelevant for captured output and would render as garbage in a `<div>`.
- Render output in `<pre>` blocks to preserve whitespace and alignment.
- This covers real-world CLI output: cargo (colored errors/warnings), jest/vitest (colored test results), eslint, grep, git diff, and most agent CLIs.

**What will NOT work without xterm.js:**
- Interactive terminal applications (vim, htop, less) — not relevant; no node type opens an interactive session.
- Progress bars that use cursor repositioning (e.g., `\r`-based spinners) — these will render as multiple lines instead of in-place updates. Acceptable: output is captured post-completion, not streamed live.
- Sixel or image-in-terminal protocols — not relevant for v1 use cases.

**Alternatives considered:**
- xterm.js — rejected: heavy (~300KB), canvas-based renderer fights the design system, no event association, overkill for captured string output.
- Raw text only (no ANSI rendering) — rejected: stripping all color from cargo/jest output degrades developer experience significantly. Color is information (red = error, green = pass).
- `ansi-to-html` package — viable alternative to `anser`; slightly larger API surface. `anser` was preferred for its smaller size and simpler interface.

**Tradeoffs:**
- No xterm.js means no future path to interactive embedded terminals without adding it later. Accepted: interactive terminals are out of v1 scope and likely out of v1.1 scope.
- `anser` dependency must be maintained. Risk is low — small, stable, MIT-licensed package with no transitive dependencies.

**Unblocks:** UI-RUN-004 (command output panel implementation).

---

### 2026-03-24 — Cross-platform changed file detection (DEC-003)

**Context:** When a Tool or Agent node runs a command, the engine could optionally detect which files were changed and log them as metadata on the `CommandExecutionCompleted` event. Three options were considered:
1. `git diff --name-only` / `git status --porcelain` before and after execution — accurate and cross-platform, but requires a git-backed workspace and adds latency to every command.
2. File system watcher (`inotify` on Linux, `FSEvents` on macOS, `ReadDirectoryChangesW` on Windows) via the `notify` crate — works for any workspace but adds a native cross-platform dependency, significant engineering complexity, and is prone to false positives (IDE temp files, build artifacts, lock files).
3. No detection in v1 — log command metadata only (command, cwd, exit code, stdout, stderr, duration_ms). Treat changed file detection as a deferred enhancement.

**Decision:** Option 3 — no changed file detection in v1. Changed file metadata is deferred to v1.1.

**Rationale:**
- The `CliAdapter` already captures the full observability artifact: command string, working directory, exit code, stdout, stderr, and duration. This is sufficient for the replay and debugging goals of v1.
- For developer workflows, the primary commands (cargo fmt, rustfmt, eslint --fix, git diff, test runners) already embed file change information in their stdout. The raw output is the most accurate change report for these tools.
- Option 2 (FS watcher) is ruled out: cross-platform watchers produce false positives (IDE temp files, build cache), add the `notify` crate dependency, require careful lifecycle management (start before command, stop after, drain the event queue), and are complex to get right across WSL2, macOS, and Windows. The added complexity is not proportionate to v1's scope.
- Option 1 (git diff) is the right approach for v1.1 but is deferred because: (a) it silently provides nothing for non-git workspaces with no error or fallback; (b) it requires two `git status` invocations per command (one before, one after), adding process-spawn latency; (c) new/untracked files are not tracked until `git add`, creating a gap between "changed on disk" and "changed per git".

**v1.1 implementation plan (non-binding):**
- Add `changed_files: Option<Vec<String>>` to `CommandExecutionCompleted` payload (additive, backward-compatible).
- In `CliAdapter::execute`: run `git -C <workspace_root> status --porcelain` before and after the command. Diff the two outputs to compute added/modified/deleted files. If `git` is not present or workspace is not a git repo, set `changed_files: None` (no error, no warning).
- Platform note: `git` is cross-platform and available on all three targets (macOS, Windows, Linux). No additional native dependency is needed.

**Alternatives considered:**
- Include git diff in v1 — rejected: non-git workspaces silently get nothing, and adding latency per command is not warranted when the core observability story (stdout/stderr) already covers the primary use cases.
- FS watcher (Option 2) — rejected: high complexity, false positives, and cross-platform dependency not proportionate to v1's scope.

**Tradeoffs:** Replay traces in v1 will not include a `changed_files` list. Users who need to know which files a command changed must read the command's stdout. This is acceptable for v1.

**Note:** This decision closes the open item listed under "Open decisions" in this file.

---

### 2026-03-27 — Character sprite node identity system (DEC-007)

**Context:** PigeonCoop's visual premise — "a game-styled developer tool" — requires more than a dark color scheme and grid overlay. The node representations (currently: icon + type abbreviation + label) are functional but generic. To deliver the game-inspired aesthetic described in the PRD and DESIGN_SPEC, nodes need a visual identity that feels like game units, not diagram boxes.

**Decision:** Adopt an animated pixel-art character sprite system for node visual identity, starting with Agent nodes.

Key choices within this decision:
- **CSS sprite-sheet animation** (not animated GIFs, not JavaScript timers): horizontal PNG/WebP sprite sheets animated via `steps()` keyframes on `background-position-x`. Controllable speed, state-driven, no GIF color limitations, performant.
- **Per-state animation mapping:** each of the 8 node states maps to a distinct sprite animation or speed variant, so state changes are visible without reading the text badge.
- **Health bar for context/token usage:** an overlay bar on agent nodes visualizes LLM context window fill percentage using RPG health-bar conventions (green → amber → red).
- **Game backdrop:** a tiled pixel-art terrain background behind the React Flow canvas adds environmental depth without competing with node readability.
- **Incremental rollout:** Agent nodes receive sprites first. Other node types retain text-based identity until dedicated assets exist. The component architecture (`AgentNode` registered separately from `WorkflowNode`) supports this without changing all 7 node types at once.
- **Asset convention:** source assets in `assets/character-sprites/<dated-folder>/`; deployed assets in `apps/desktop/public/sprites/` (Vite static serving).

**Rationale:** The game visual identity is a primary differentiator for the product, not a cosmetic add-on. The sprite approach is technically straightforward (CSS-only animation), respects `prefers-reduced-motion`, scales correctly with React Flow zoom via `image-rendering: pixelated`, and can be adopted incrementally as new assets are created.

**Full specification:** [`docs/VISUAL_IDENTITY.md`](VISUAL_IDENTITY.md) is the authoritative reference for all implementation details.

**Alternatives considered:**
- Animated GIFs — rejected: 256-color limit, no speed control, larger file size than WebP.
- JavaScript-driven canvas animation — rejected: adds complexity, breaks React rendering model, harder to sync with node state.
- Richer SVG icons per node type — rejected: doesn't achieve the game-unit feel; SVG animation is harder to synchronize with state.
- Keep text-based nodes permanently — rejected: misses the core product differentiator.

**Tradeoffs:**
- Requires dedicated pixel-art assets per node type. Until assets exist, node types fall back to text-based rendering. This is acceptable and expected.
- Health bar requires token usage data from the provider adapter. It is hidden when data is unavailable, so it degrades gracefully.
- Backdrop adds a visual layer that must be tested at all React Flow zoom levels.

**Blocks:** SPRITE-001, SPRITE-002, SPRITE-003, SPRITE-004, SPRITE-005.

---

### 2026-07-08 — Procedural canvas rendering for backdrop and character sprites (DEC-008)

**Context:** DEC-007 established the character-sprite node identity system on a WebP sprite-sheet pipeline (86×86 frames, CSS `steps()` animation, assets in `public/sprites/`) and explicitly rejected JavaScript-driven canvas animation. It also assumed a tiled WebP terrain image for the game backdrop, gating SPRITE-003 on asset availability and SPRITE-005 on per-character asset commissions. A high-fidelity design handoff (`assets/design_handoff_city_backdrop_pigeon_sprites/`) has since delivered both visual pieces as **procedural canvas code**: a seeded, seamless 1024×1024 pixel-art night-city tile (`cityDrawing.ts` + `CityBackdrop.tsx`) and a 26×24 hand-authored pixel-grid pigeon (`pigeonDrawing.ts`) whose poses and state tints are drawn at runtime — no image assets at all. The drawing modules are written as real TypeScript/React source targeting this repo's paths, with final palettes and pixel layouts.

**Decision:** Adopt procedural canvas rendering as the **primary** rendering approach for both the game backdrop and node character sprites. This amends DEC-007 in three ways:

1. **Backdrop is fully procedural.** The city tile is drawn by `drawCityTile` (seeded, deterministic) and mounted via `<CityBackdropViewportSynced>` inside React Flow. The `public/backdrops/` WebP-tile plan is retired. The backdrop remains static and non-interactive per VISUAL_IDENTITY.md §6 constraints.
2. **The agent sprite is procedural.** A new `PigeonSprite` canvas component calls `drawPigeon`/`poseForState` per animation tick. Run state is carried by the pigeon's neck-patch tint (`NECK_BY_STATE`, same semantic hues as the existing glow system) with no frame/box around the character; the container-level `.wf-node` glow states are retained on top. Future node-type characters (SPRITE-005) are authored the same way — ASCII pixel grids in code — removing the external asset-creation dependency entirely.
3. **The "no JavaScript animation timers" rule is amended.** DEC-007's CSS-only constraint served the WebP pipeline; procedural drawing requires a JS tick. The amended rule: canvas sprites animate from a **single shared low-frequency tick** (~100ms) for all sprites — never one timer per node — and the tick freezes under `prefers-reduced-motion: reduce`. One-shot poses (`succeeded`/`failed`) hold their final frame.

The WebP sprite sheets from SPRITE-001 (`public/sprites/`) are retained as **legacy/fallback assets** — not deleted, not extended. If static sheets are ever wanted again (e.g. palette previews or export), render the procedural poses to offscreen canvases and stitch — do not hand-author new WebP frames.

**Alternatives considered:**
- Keep WebP as primary, use procedural only for the backdrop — rejected: splits the character pipeline in two, keeps the per-character asset-commission bottleneck that had SPRITE-005 parked at low priority, and the procedural pigeon is already palette-matched to the backdrop while the WebP pigeon is not.
- Pre-render procedural poses to WebP strips and keep the CSS `steps()` system — viable and preserves the DEC-007 rule, but adds an export/build step for zero user-visible benefit; kept as a documented fallback path if the shared tick shows measurable cost.
- Reject the handoff and commission tile/sheet images matching the old specs — rejected: the handoff is final-fidelity and eliminates the asset bottleneck; re-deriving it as images is pure waste.

**Tradeoffs:**
- A JS animation tick enters the frontend. Bounded: one interval for all sprites, ~10Hz, pausable; canvas redraws of a 26×24 grid are trivial.
- Pixel art now lives in code. Editing a pose means editing an ASCII grid, not an image editor — acceptable for a developer-first project, and grids are reviewable in diffs.
- Two pigeon renditions exist during transition (legacy WebP, procedural). The procedural one is canonical; VISUAL_IDENTITY.md marks the WebP tables as legacy.

**Follow-up implications:** SPRITE-002, SPRITE-003, SPRITE-004, SPRITE-005 have been rewritten on the workboard against this decision. VISUAL_IDENTITY.md §2/§3/§4/§6/§8/§10 updated in the same change. Optional v1.1 item: WebP export of procedural poses (see handoff README "Assets").

---

### 2026-07-09 — Headed interactive agent execution for claude (DEC-009)

**Context:** The `AgentCliAdapter` pipes the prompt to the agent CLI's stdin. For `claude`, piped (non-TTY) stdin silently falls back to headless print mode. Claude pricing/terms differ between headless and interactive use, so the product requirement is that claude agent nodes run as **genuinely interactive (headed) sessions** while the engine still captures structured output and drives run state deterministically.

**Decision:** Agent nodes with `provider_hint: "claude"` and no explicit `command` execute as an interactive session inside a PTY (`portable-pty`), rendered live in the Live Run View via an xterm.js terminal the user can watch and type into. Mechanics:

1. **Spawn:** `claude --session-id <uuid> [--model <alias>] --permission-mode <mode> --settings <hook-json> <prompt>` is spawned in a PTY (argv array, no shell) with cwd = workspace root. The prompt is the initial argument, not stdin.
2. **Turn completion:** a `Stop` hook is injected via `--settings` whose command writes the hook's stdin JSON to a per-session sentinel file. The hook payload carries `last_assistant_message` and `transcript_path`, so the engine never guesses transcript locations.
3. **Output extraction:** the final assistant message text comes from the Stop-hook payload's `last_assistant_message` (primary), with the transcript JSONL at `transcript_path` (`type: "assistant"` entries → `message.content[].text`) as fallback — read at turn end while the session is live, because the CLI rotates transcript files on exit (verified empirically). TUI stdout is never scraped. `AgentOutputMode` (DEC-005) applies to that text for interactive sessions: `Raw` wraps it as `{"raw": ...}`, `JsonStdout`/`JsonLastLine` parse it.
4. **Completion semantics:** new additive optional field `completion_mode` on `AgentNodeConfig` (default `auto`). `auto`: when the Stop hook fires, the engine sends `/exit` to the session and completes the node. `manual`: the node transitions Running → `Waiting` (existing state-machine transition), the session stays open for the user to keep steering claude in the terminal, and the node completes only when the user triggers *Complete node* in the Live Run View (Tauri command), which finalizes from the latest transcript state.
5. **Permissions:** new additive optional field `permission_mode` on `AgentNodeConfig`, mapped to `--permission-mode` (default `acceptEdits` so unattended runs don't stall on file edits). Remaining TUI prompts (including the workspace-trust dialog and first-time MCP-server approval on first use of a directory) are answerable in the embedded terminal; `retry_policy.max_runtime_ms` remains the backstop.
6. **Terminal streaming:** raw PTY bytes stream to the frontend over a dedicated Tauri window event (`agent_terminal_output`) and keystrokes return via a command (`agent_terminal_input`) — they do **not** enter the append-only run event log. The event log receives the same typed `AgentEventKind` sequence as before, with output chunks derived from the transcript.

Neither new config field bumps `schema_version` — both are additive optional fields per the DEC-001 policy. Non-claude providers (`openai`/codex, custom commands, and any node with an explicit `command`) keep the existing pipe-based path unchanged.

**Relationship to prior decisions:**
- **Partially supersedes DEC-004:** xterm.js is now added — but only as the interactive session terminal for running Agent nodes. The `anser`-based custom output panel remains the renderer for Tool node output and post-hoc event review; DEC-004's rationale (event association, design-system fit for captured strings) still stands for that surface.
- **Amends DEC-005:** for interactive sessions, `output_mode` operates on the transcript's final assistant message instead of raw stdout. Pipe-path semantics are unchanged.

**Alternatives considered:**
- Hidden PTY (no UI) — rejected: only technically "headed", user cannot see or steer the session, and permission prompts would stall invisibly.
- External terminal window — rejected: flaky on WSL2 (launching Windows terminals from the Linux side), session lives outside the app, no event association.
- Keep headless `-p` with `--output-format json` — rejected by product constraint (pricing/terms of headless use).
- Transcript-path derivation from the workspace slug — rejected in favor of reading `transcript_path` from the Stop-hook payload; the slug algorithm is an undocumented CLI internal.

**Tradeoffs:**
- xterm.js (~300KB) enters the bundle after DEC-004 declined it; scoped to the Live Run agent terminal only.
- The engine depends on claude CLI behaviors (`--session-id`, `--settings` hooks, transcript JSONL shape) that are versioned with the CLI. If the sentinel never appears (old CLI, hook misconfiguration), the node fails with a clear reason after timeout rather than silently degrading to headless.
- `portable-pty` native dependency added to the workspace.
- Interactive sessions cannot run fully detached from a display; the desktop app is a hard requirement for agent nodes on the claude path (acceptable: this is a desktop-first product).

**Unblocks:** evergreen registry (DEC-010) UI changes ride along in the same node-inspector surface.

---

### 2026-07-09 — Evergreen provider/model registry (DEC-010)

**Context:** The curated model lists in `apps/desktop/src/types/providers.ts` (per DEC-006) go stale as providers ship new models — the Claude list offered `claude-opus-4-6`-generation IDs while newer models existed, and the Codex list didn't match the user's configured default. Gemini support is unused and dropped.

**Decision:**
1. **Claude models are CLI aliases**, not dated IDs: `opus`, `sonnet`, `haiku`, `fable`. The claude CLI resolves each alias to the latest model of that tier, so the dropdown never goes stale. Users who need to pin an exact dated model ID use the existing "Other…" free-text entry.
2. **Codex shows the configured default**: a small Tauri command (`get_codex_default_model`) reads `model = "..."` from `~/.codex/config.toml` so the model dropdown's no-model option displays what bare `codex` will actually use; free-text entry covers explicit overrides. This is a narrow exception to DEC-006's "no provider IPC" rule — it reads *local machine state*, not static registry data.
3. **Gemini is removed** from both `PROVIDER_REGISTRY` (Rust) and `KNOWN_PROVIDERS` (TS). Saved workflows with `provider_hint: "gemini"` degrade gracefully to the existing unknown-provider fallback (hint used as raw command), so no migration is required.

**Alternatives considered:**
- Refresh button hitting provider model-list APIs — rejected: requires raw API keys (`ANTHROPIC_API_KEY`/`OPENAI_API_KEY`) that subscription-auth CLI users typically don't have; adds network + caching machinery for marginal benefit over aliases.
- Keep curated dated IDs and update them each model launch — rejected: this is the maintenance treadmill being escaped.

**Tradeoffs:** alias resolution delegates model choice to the installed CLI version (older CLI = older "latest"); acceptable, since the CLI is also what executes the session. Pinning exact models remains possible via free text.

---

### DEC-011 — Unified single-screen workspace (replaces the four routed views)

**Status:** accepted, implemented (frontend); doc/spec follow-ups listed below.

**Context:** The UI was four keyboard-routed views (Builder / Live Run / Replay / Library) whose connections were implicit and partly broken: Library's "Open" button never actually loaded the workflow into the Builder (`App.openBuilder` ignored the id); Live Run only showed events received *after* mount, so opening an in-flight run gave an empty feed; Replay rendered node states as a text list, not a graph; starting a run required finding a per-card "Start Run" form and retyping the workspace path every time; token-usage derivation was duplicated verbatim in two views. User feedback: "so many panes that feel like they aren't connected but are."

**Decision:** One screen with three regions, no view routing:
- **Workflow sidebar** (`components/sidebar/WorkflowSidebar.tsx`) — always-visible library: workflows (new/import/export) with the selected one expanded to show run history. Selecting a workflow loads it onto the canvas; selecting a run opens the run surface.
- **Top bar** (`app/App.tsx`) — editable workflow name, Save (Ctrl+S), Validate, a **persisted** workspace-root input (`localStorage: agent-arcade.workspaceRoot`), and one **Run** button that saves the canvas, creates the run, starts it, and opens the run surface.
- **Stage** — either `views/DesignSurface.tsx` (edit mode: palette + canvas + inspector + floating validation overlay; exposes `buildWorkflow()` handle) or `views/RunPanel.tsx`.

**Live and replay are unified** in `RunPanel`: everything derives from the event log (`deriveNodeStates`, new shared `state/deriveTokenPcts.ts`) at an index. Following the live tail = index at end (LIVE badge, auto-scroll); scrubbing = an earlier index on the same timeline. The panel backfills `list_events_for_run` on open and dedupes against streamed `run_event_appended` by `event_id`, fixing the mid-flight-open bug. The graph is the real workflow canvas with state overlays (replacing Replay's text list). No backend changes; one IPC helper added (`ipc.validateWorkflow`, command already existed).

**Alternatives considered:**
- Keep four views but fix the broken links (load-on-open, backfill) — rejected: preserves the disconnected-panes mental model and the Live/Replay duplication.
- Tabbed single window (views as tabs) — rejected: still hides the workflow↔run relationship the sidebar now makes structural.
- Backend-driven "open run" navigation events — rejected: UI concern, engine stays authoritative on execution only.

**Tradeoffs:** removed the 1–4 view keyboard shortcuts and the four-view vocabulary that older docs/E2E specs used (specs ported, see below); the NODES status list panel was folded into the graph + event feed; `App.tsx` now owns more state (library, selection, run controls).

**Implemented in this change:** deleted `views/{BuilderView,LibraryView,LiveRunView,ReplayView}.tsx`; added `WorkflowSidebar`, `DesignSurface`, `RunPanel`, `state/deriveTokenPcts.ts`; rewrote `app/App.tsx`; top-bar/sidebar/run-panel/scrubber CSS in `styles/global.css` (incl. previously missing `.toolbar-btn` and `.timeline-scrubber` styles); replaced the four view test suites with `App/WorkflowSidebar/DesignSurface/RunPanel` suites (174 frontend tests green, `tsc` clean); ported all six E2E specs in `tests/e2e/specs/` to the new selectors/flows (`node --check` clean; **not executed** — see repo Discoveries about sandbox E2E).

**Follow-up implications (remaining work):** *(all resolved 2026-07-10 — see DEC-012)*
1. ~~Visual verification~~ — done via the full headed E2E suite (all 6 specs green in the sandbox; see DEC-012 for the bugs it surfaced).
2. ~~DESIGN_SPEC.md §4/§13 rewrite~~ — done; §4 now describes the unified workspace, §13 shortcut map updated (1–4 nav removed, Ctrl+S added), duplicate §13 heading renumbered to §14.
3. ~~E2E specs unverified~~ — executed and green after fixing spec drift (non-UUID edge ids in `builder.spec.js`, wrong `HumanReviewDecision` shape in `replay.spec.js`, missing `created_at` in `failure.spec.js`, compound vs descendant `.wf-node--failed` selector).
4. ~~Delete-workflow affordance~~ — added to the sidebar (confirmation → `delete_workflow` → open next workflow or empty canvas).
5. ~~Dead CSS~~ — pruned (`.lib-card*`, `.lr-hud*`, `.lr-node-*`, `.lr-detail-*`, `.replay-*` panels, `.library-*`, `.view*`, `.lib-welcome*`).
6. ~~Global `run_status_changed` subscription~~ — added in App; chips update for non-open runs, terminal transitions refetch the run for `ended_at`.
7. ~~TESTING.md / workboard reconciliation~~ — TESTING.md rewritten for the new suites and ported spec flows; workboard references are all in `done` tasks (historical record, intentionally untouched).

---

### DEC-012 — Fixes and semantics locked in by the first full E2E pass (2026-07-10)

**Status:** accepted, implemented.

**Context:** Executing the DEC-011-ported E2E suite for the first time (headed, in the WSL2 sandbox) surfaced that several "ported but unverified" flows had never actually worked against the real backend, plus one production bug that only manifests outside mocked unit tests.

**Decisions / fixes:**
1. **Canvas save must satisfy the Rust serde contract.** `WorkflowDefinition.default_constraints` is `#[serde(default)]` on a **non-Option** struct: absent is fine, explicit `null` is rejected. `flowToWorkflow` now omits the field (TS type made optional), and never-configured palette nodes serialize the same per-kind config skeleton the inspector uses (`defaultConfig`, now exported) because `NodeConfig::from_value` rejects `null`. This bug predated DEC-011 (old BuilderView had it too) — UI save had *never* succeeded against the real backend.
2. **Sidebar selection always loads the persisted definition.** `App.handleSelectWorkflow` fetches via `get_workflow` instead of trusting the cached `list_workflows` entry (stale after IPC updates), and re-clicking the open workflow reloads it (canvasKey gets a per-open nonce so the canvas remounts). Tradeoff: re-clicking discards unsaved canvas edits — accepted because selecting a *different* workflow already did, and "click card = load persisted state" is one consistent rule.
3. **Run-surface polling refetches the event log and stops at terminal.** The 2s fallback poll (needed where Tauri push events are dropped, e.g. WebKitWebDriver) previously refetched events only while `paused`, so a live run's graph/feed froze without push delivery. It now appends the log (deduped by `event_id`) every poll and stops polling after one final fetch once the run is terminal. This makes the code match what TESTING.md already claimed.
4. **State updaters must be StrictMode-pure.** `RunPanel.appendEvents` marked event ids seen *inside* the `setEvents` updater; StrictMode's double-invocation made the second call see everything as duplicate and return the old state — **every run opened mid-flight or finished showed an empty feed/timeline in dev builds**. Dedupe now happens before `setState`. Rule for future code: never mutate refs inside a state updater.
5. **Sidebar card actions live in normal flow.** The selected card's Export/Delete buttons were absolutely positioned over the name row; with two buttons the card's center point landed on Export (which `stopPropagation`s), silently eating selection clicks — for WebDriver *and* real users. Actions are now a flow row under the card meta.

**Alternatives considered:** teaching specs to click card edges instead of fixing the overlay (rejected: real-user misclick surface); making `default_constraints` `Option` in Rust (rejected: `RunConstraints::default()` semantics are correct, the frontend just violated the contract); keeping the paused-only poll and requiring push events (rejected: contradicts TESTING.md and fails in automation environments).

**Follow-up implications:** none open. E2E runbook for this sandbox recorded in TESTING.md §3 and AGENTS.md Discoveries.

---

### DEC-013 — RPG command workspace visual overhaul (2026-07-10)

**Status:** accepted; implementation in progress.

**Context:** The procedural pigeon, wrench-bot, and pixel-city direction made the
workflow canvas visually distinctive but did not reach the polish of a modern
creative tool. Design and run also replaced the central stage wholesale, which
preserved a single-window shell but still interrupted spatial context. The user
requested a complete dark-only overhaul with game identity as a central concern,
permission to leave the pigeon/city identity behind, and generated imagery where
it materially improves the product.

**Decision:** Agent Arcade adopts a dark RPG/MMO command-interface identity with
modern creative-tool structure. The workspace remains one screen and is organized
as a top command bar, workflow library rail, persistent command canvas, contextual
right panel, and collapsible run activity deck. Selecting a run makes the graph
read-only and event-derived without navigating away from the workspace. Generated
art supplies atmosphere and stable role identity; all status, controls, labels,
meters, focus, and accessibility cues remain deterministic code-native UI.

The procedural city and character renderers from DEC-008 are retired from active
use. Existing files may remain temporarily while imports and tests migrate, but
new visual work must follow `VISUAL_IDENTITY.md`.

**Alternatives considered:** polishing the existing pixel-city system was rejected
because it preserves the identity the overhaul is intended to replace; separate
design/run pages were rejected because they recreate the navigation problem that
DEC-011 solved; fully illustrated fantasy UI chrome was rejected because bitmap
controls age poorly, scale poorly, and obscure technical state.

**Tradeoffs:** generated assets add application weight and require explicit fallback
behavior; a persistent context panel and activity deck increase shell coordination;
the visual change invalidates some snapshot assumptions and requires headed visual
verification. Backend state ownership, event replay semantics, IPC contracts, and
workflow schemas are unchanged.

**Follow-up implications:** update the design and visual identity docs, store runtime
art under `apps/desktop/public/assets/command-deck/`, verify fallback icons and image
loading, and capture the workspace at the desktop sizes listed in
`VISUAL_IDENTITY.md`. The accepted implementation uses generated four-frame
transparent sprite strips for every role, driven by the existing singleton
animation tick; the initial square role art remains as fallback identity.

### 2026-10-27 — Assistant-owned workflows with optional project workspaces (DEC-014)

**Status:** accepted target direction; implementation pending.

**Context:** The project has a useful Rust model/event/state/persistence foundation
but a desktop-first workflow editor and visual identity no longer match the
desired experience. Current coding assistants already execute planning, task
authoring, and bounded worker loops. The developer wants to package that workflow
for use from an existing assistant and optionally open a desktop or terminal
workspace. Firstmate's instruction/tool distribution and Graphify's skill, CLI,
MCP, and visualization entry points informed the packaging discussion; their
autonomy and knowledge-graph features are not adopted wholesale.

**Decision:**

1. The assistant session owns real execution, dispatch, worker/process lifetime,
   routing, retries, permissions, and task-cycle decisions. Rust validates and
   persists reported activity and exposes recorded projections, evidence queries,
   replay, and mock simulation. It does not silently supervise/continue work when
   the owner exits. A valid report is not independent proof of its claims.
2. Package the product as a skill + CLI + MCP toolset. Desktop (Tauri + React/TS)
   and a simplified Rust terminal workspace are optional clients over one shared
   application boundary. A recorder companion may coordinate local writes; it
   gains no authority to dispatch real work. Headless use cannot require Tauri,
   WebKit, or a display. Native-Rust desktop rendering is not required.
3. Keep a general explicit workflow model. The first built-in template packages
   project-plan -> edit-workboard -> ralphloop(start-task, explicit bound).
   Planning direction precedes board authoring. One fresh worker handles at most
   one ready task per cycle; the owner halts on limit, failure, blocking,
   invalid/missing summary, or no progress. Board edits remain in project skills.
4. Identify outer task cycles separately from node retries. This does not require
   graph back-edges: the existing DAG restriction in DEC-002 remains for individual
   workflows. Dynamic graph rewriting and unbounded spawning remain out of scope.
5. Project context means plans/document revisions, board snapshots/dependencies,
   cycles/runs, artifacts, file-change evidence, and verification. Source-code
   knowledge-graph extraction is not a v1 requirement. Captured evidence,
   assistant assertions, attribution limits, and missing coverage stay distinct.
6. Simulation means mock execution of routing, review, retry, and bound paths.
   It cannot invoke real agents/shells/network tools or write to the selected
   repository. It may persist isolated simulation data in application storage.
   Replay reads history without execution. Neither predicts real agent outcomes.
7. Native Windows and Linux execution are both v1 release requirements. Windows
   may be the primary UI development environment; Linux remains a native test
   target. Windows UI-to-WSL execution and macOS release gating are deferred.
8. Replace mandatory RPG art/sprites/backdrops and canvas-first onboarding with
   an evidence-focused project workspace. Reuse code/assets where helpful, but
   presentation must earn space by explaining work. Desktop and terminal share
   semantics, not pixel-identical layouts.
9. Control actions are requests to the owner. Request, acknowledgment, and observed
   outcome are separate. Lost contact is incomplete coverage, never inferred
   success/failure/cancellation. The recorder cannot approve work or substitute a
   new agent. Publishing still requires explicit authorization.

**Alternatives considered:**

- A persistent Rust runtime owning all real execution: rejected for this direction
  because the user wants the assistant session to own runs, with Rust supporting
  recording and visualization.
- A UI-only repaint: insufficient to provide skill/CLI/MCP workflows and optional
  viewers, and preserves desktop-first entry friction.
- A skill with unstructured terminal-log scraping: rejected because replay,
  evidence attribution, bounded cycles, and control requests need typed records.
- Rebuilding the desktop renderer in native Rust: unnecessary; existing Tauri/React
  rendering can remain an optional client.
- Adopting Firstmate's broader crew/remote-home model or Graphify's code-extraction
  pipeline: deferred; the accepted scope is bounded local project activity.
- Windows-only execution: rejected; Linux execution is also required in v1.

**Tradeoffs:** Assistant-owned work cannot be observed or controlled beyond the
selected harness's reporting/capture capabilities. Rust cannot guarantee complete
logs or kill arbitrary child processes on its own. Owner loss requires honest gap
display and explicit reconciliation. Supporting two native OSes adds shell, PTY,
path, cancellation, packaging, and verification work. Multiple clients need shared
durable ordering/idempotency without becoming independent executors.

**Compatibility and supersession:** DEC-001 schema/revision separation, typed
models, append-only events, state-machine validation, and local SQLite remain.
DEC-002's graph-loop deferral remains; bounded outer task cycles are now required.
DEC-009's current interactive Claude path remains legacy behavior, but its
desktop-required ownership assumption is superseded for the target. DEC-011's
selection continuity and unified live/replay projection remain useful; its fixed
layout is not mandatory. DEC-007/008/013 art and sprite mandates are superseded.
The earlier desktop-only distribution and future-only CLI scope are superseded.
Current binaries, package IDs, workflow schemas, event schemas, SQL storage, and
Tauri commands remain unchanged in this pass.

**Follow-up implications:** Define versioned owner/source/coverage/mode/cycle and
control/evidence contracts with migration examples before changing wire/storage
schemas. Extract services from Tauri handlers/TauriEventLog, isolate legacy real
execution, add CLI/skill and MCP, then mock simulation and optional clients.
Preserve legacy traces without invented provenance. Verify native Windows and
Linux and revalidate provider-specific behavior before adapter changes. Reconcile
the existing workboard explicitly rather than treating legacy desktop tasks as
the next implementation plan. See INTEGRATION_CONTRACT.md and the draft tasks.

### 2026-10-27 — Fresh pixel-character workspace and visual asset reset (DEC-015)

**Status:** accepted visual direction; design/implementation pending.

**Context:** DEC-014 removed mandatory RPG styling. The user clarified that the
existing art should be discarded as a design direction and the desktop should
receive an entirely new UI/look, with bit/pixel characters that translate into
the simplified Rust terminal client. The visualizer's project-inspection purpose
and assistant-owned execution model remain unchanged.

**Decision:** Design a new pixel-character workspace and coherent original asset
family. Character identities represent assistant/worker sessions; stations show
task/phase context; explicit links represent dependencies/routing. Selection
reveals task/run evidence, changes, checks, and output. These are presentation
concepts, not new workflow node kinds or execution authority. Exact character
species, layout, palette, and asset technique are design-pass choices.

Use cell-based/block/ASCII equivalents in the terminal, with plain text fallback
and the same identities, state labels, selection meaning, and evidence. Do not
force desktop sprite imagery into terminal cells. Keep code, diffs, and interface
text readable; pixel styling does not require pixelating all content.

The current RPG portraits/sprites/backdrops/fantasy chrome and older pigeon/city
assets are retired design inputs. Do not reskin or reuse them as the new UI's
fallback art. Keep existing files only until the legacy implementation is replaced;
remove active imports/deployed legacy assets during migration, with source/archive
cleanup handled explicitly. No asset files are deleted in this documentation pass.

**Alternatives considered:** Recoloring the current RPG interface was rejected
because the user wants a fresh UI and look. Restoring the old pixel-city/pigeon
system was rejected as an assumption that a previous asset family matches the
new direction. A generic dashboard without character identity would omit the
requested bit/pixel theme. Rendering identical raster sprites in every terminal
would compromise portability and compact layouts.

**Tradeoffs:** Fresh visual design and assets add work and invalidate some old
layout/art assumptions. Desktop and terminal need separate rendering treatments
but shared identity/state semantics. Animation must respect reduced motion and
recording coverage; it cannot imply live work, predicted progress, or spawned
workers that do not exist in the record.

**Follow-up implications:** Produce paired desktop and terminal design studies
before building the replacement clients. Establish new assets, static/text
fallbacks, and tests for native Windows/Linux terminals, narrow layouts, replay,
stale owner contact, and reduced motion. Update client draft tasks to depend on
that design work. This refines DEC-014's visual baseline and supersedes its option
to reuse old art; it does not revive DEC-007/008/013 or alter backend contracts.

**Interaction refinement:** Default node/edge presentation becomes one character
walking to another, facing them and playing an interaction. Agent A -> declared
Tool/action -> Agent B is expressed as a visit; a shared station/prop is optional
context rather than the required mediator. Exact nodes, directed edges,
conditions, artifacts, and failures remain available through selection and a
diagnostic relationship view. Action is not a new node taxonomy entry. Movement
does not invent chatter, concurrency, routing, or outputs. Sequential actors'
prior contributions remain distinct from current activity. The camera reference
is Sunnyside World's elevated, square-aligned near-top-down pixel workspace;
early imagegen character/idle studies are exploration, not deployed sprite assets.

**Animation-runtime refinement:** Target production sprite sheets/atlases with
idle, walking and interaction clips, consistent frame bounds, anchors, facing,
timing and two-character offsets. Prototype a small Rust presentation runtime
against a reusable animation library before choosing implementation. The runtime
owns positions, visual sequences and frame sampling, separate from execution and
workflow state machines. Tauri/webview drawing versus a Rust-rendered surface is
a separate integration choice. Replay seeks, interruption and reduced motion
reconstruct/settle the scene without delaying work or playing old walking queues.

## DEC-016 — WSL visual prototype baseline: Pixi Canvas and shared Rust sampling

**Date:** 2026-10-27

**Status:** accepted for the WSL prototype and its next iteration. Production
adoption, physical Linux hardware qualification and native Windows release
verification remain open. This does not migrate the running application.

**Context:** DEC-015 called for a bounded movement/sprite-sheet experiment before
selecting playback and drawing integration. The renderer lab compared direct
Canvas, PixiJS WebGL/Canvas, and native Macroquad using synthetic activity, a fresh
registered atlas and shared scene geometry. It exercised actual editor exports,
Rust/native-WASM sampling, private-display WebKit/Tauri, CLI attachment and replay.
The user accepted pinning the findings for WSL while deferring further work.

**Decision:** Use pinned PixiJS 8.22 with the Canvas backend selected explicitly
for the WSL scene prototype. Keep inspection controls in HTML/React and keep the
deterministic visual sampler in Rust, compiled natively and to WASM for webview
sampling. Use renderer-neutral PNG+JSON clips with explicit durations, logical
frame bounds, trim offsets, foot anchors and interaction metadata. Viewers remain
optional observers; animation cannot own execution state or delay outcomes.

The prototype's active-pair and selectable-session-list presentations retain all
fixture records while avoiding the unreadable 100-sprite crowd. Keep the direct
Canvas adapter and native Macroquad renderer as experimental references.

**Alternatives considered:** Direct Canvas works and has a smaller payload and
lower measured submission cost, but Pixi's scene/texture facilities are preferred
for the intended animated workspace. Pixi WebGL performs well in Windows Edge,
but its tested WebKit/software path corrupts sprites, including 8.22; feature
availability alone is insufficient to select it. Native Macroquad renders
correctly on Linux but introduces separate native inspector/embedding work.
Bevy was not benchmarked and is unnecessary for the bounded scene requirements.

**Tradeoffs:** Pixi adds an optional viewer dependency and measured 1.4–2.9 ms
p95 submission cost for the tested 2/20/100-actor workload. Shared Rust/WASM adds
a build boundary but avoids maintaining separate presentation samplers or sending
per-actor frame IPC. WSL/Xvfb software captures are reproducible compatibility
evidence, not physical Linux hardware/DPI/input or native Windows guarantees.
The WebKit WebGL corruption's upstream cause is still unresolved. Generated
concept art still needs registered directional/paired production animation.

**Follow-up implications:** Resume from
[the renderer handoff](../experiments/renderer-lab/HANDOFF.md),
[full findings](../experiments/renderer-lab/PRODUCT_VERDICT.md), and
[saved gallery](../experiments/renderer-lab/evidence/product-index.html).
Keep the package version/backend explicit, version the production asset/WASM
boundary before adoption, complete directional art, and verify real-platform
packaging/input/graphics separately. Native Windows helpers still return OS
error 5 on this machine. No security controls were changed. Existing production
identifiers, workflow/event schemas and the canonical board are unchanged.

## DEC-017 — Harness scope, hook-first capture and execution-loop details

**Date:** 2026-12-04

**Status:** accepted; implementation pending. Refines DEC-014 without changing its
ownership model.

**Context:** DEC-014 left harness scope, capture mechanism, write coordination,
control delivery, privacy and naming as implementation details. A review against
current agentic tooling found they shape every draft task. Claude Code and Codex
both expose lifecycle hooks, on-disk session transcripts and schema-constrained
headless output (`claude -p --json-schema`, `codex exec --output-schema`). Skills
follow the open Agent Skills (SKILL.md) format; AGENTS.md is the shared
instruction file. Worktree-per-task is now common practice for agent workers.
Native Rust helpers built on the primary Windows machine fail with OS error 5.

**Decision:**

1. **Harnesses.** v1 supports Claude Code and Codex. Adapters target the shared
   conventions (Agent Skills SKILL.md, AGENTS.md, hook-style lifecycle events) so
   other harnesses can be added later as capture profiles; no other harness is a
   v1 requirement.
2. **Storage and write coordination.** Each CLI/MCP/viewer process opens the
   project's SQLite database directly. Coordination uses SQLite transactions
   (WAL mode, busy timeout, unique report identities and per-run sequence numbers
   allocated inside the append transaction). No recorder daemon is required in
   v1; one may be added later without gaining dispatch authority.
3. **Hook-first capture.** Harness hooks and session transcripts are the primary
   evidence sources; assistant-submitted reports are a secondary, labelled
   assertion source. Each record carries its source tier: `hook`, `transcript`,
   `artifact` (file/diff/check output) or `assistant_report`. Capabilities a
   harness lacks are recorded as missing coverage. OpenTelemetry export may be
   ingested later; it is not a v1 dependency.
4. **Control delivery through hooks.** Viewer/CLI/MCP control requests are stored
   as pending records. Harness hooks (pre-tool and stop events) read pending
   requests for their session and block, halt or surface them to the owner; the
   owner's acknowledgment and observed outcome are recorded separately. No push
   channel into a running session is assumed.
5. **Structured worker summaries.** Each ralphloop worker returns a versioned
   JSON summary validated against a published JSON Schema, using the harness's
   schema-constrained output where available. The `RALPH-SUMMARY` text trailer is
   a legacy fallback only; malformed or missing JSON halts the loop.
6. **Worktree per task cycle.** Each worker cycle runs in its own git worktree and
   branch created from a recorded base commit. File-change evidence is that
   branch's diff against the base. Merging back follows the existing publish
   policy and needs explicit user authorization. Cycles stay sequential in v1.
7. **Redaction and retention.** Captured content is redacted before it is
   persisted: built-in secret/token patterns plus user-configured patterns and
   path globs, with environment variable values never stored. Redactions are
   recorded as typed gaps so replay never presents redacted content as complete.
   Retention is configurable (default keep, with a prune command); full
   transcript capture is opt-in per project; exports apply the same redaction.
   All data stays local.
8. **Skill evaluation.** The packaged skill gets a scripted eval suite with
   stubbed workers that checks loop behavior: bound checked before dispatch,
   halts on failure/blocked/malformed summary/no progress, one task per cycle.
9. **Native Windows verification** runs on a separate Windows machine where Rust
   build outputs can execute. CI Windows runners are optional extra coverage.
   The primary machine's OS error 5 is not investigated by changing security
   controls; WSL/Linux results never stand in for native Windows.
10. **Naming.** The product, binaries, packages, app identifier and data paths
    become `pigeoncoop`. The rename happens in the final packaging task, with a
    one-time migration of existing local data; `agent-arcade` remains until then.

**Alternatives considered:**

- Assistant self-reporting as the primary source: rejected; it depends on the
  model remembering to call tools and cannot distinguish claims from captures.
- A recorder daemon owning all writes: deferred; SQLite transactions meet the
  idempotency/ordering needs with fewer moving parts.
- Parsing the free-text summary trailer: replaced by schema-validated JSON.
- Shared-checkout workers with dirty-baseline attribution: replaced by worktrees;
  dirty-baseline rules remain only for captures outside a worker worktree.
- Supporting every assistant in v1: rejected as scope.
- Renaming early: deferred to packaging at the user's choice.

**Tradeoffs:** Hook formats differ between Claude Code and Codex and change
quickly, so capture profiles need versioning and fixtures per harness version.
Direct SQLite access from several processes requires careful transaction design
and tests under contention. Worktrees cost disk space and require cleanup and a
merge step. Redaction can hide useful content and can miss unknown secret shapes.
Native Windows verification depends on access to a second machine.

**Follow-up implications:** EVENT-900 adds source tiers, redaction gaps and the
worker summary schema. FOUND-900 specifies the SQLite concurrency model. New
tasks cover hook capture (ADAPT-901), hook-delivered control requests (ADAPT-902),
redaction/retention (FOUND-903) and skill evals (TEST-901). ADAPT-900 adopts
worktree-per-cycle; TEST-900 owns the rename and the separate-machine Windows
pass. Target MCP protocol version and optional MCP extensions (for example MCP
Apps views) are pinned in FOUND-902. Visual/asset tasks run after the core loop.
Repo skill copies remain synced from the external skills source; their
consolidation to `.agents/skills/` is handled there, not in this repository.

## DEC-018 — Versioned assistant report contract (EVENT-900)

**Date:** 2026-12-04

**Status:** accepted; types, schemas, examples and migration implemented.
Producers (append services, CLI/MCP, hook capture) remain pending.

**Context:** DEC-014/DEC-017 require owner/source identity, source tiers,
coverage, typed redaction gaps, task-cycle worktree references, explicit modes,
correlated control requests and a worker-summary JSON Schema, without inventing
provenance for legacy desktop traces. Several details were open: where the new
fields live, how report identity and duplicates behave, where replay fits among
modes, and what tier a viewer-created control request has.

**Decision:**

1. **Separate versioned envelope.** New records use `ReportEnvelope`
   (`schema_version: 1`, `schemas/assistant-report.v1.schema.json`) stored in a new
   `reports` table. The legacy `RunEvent` envelope and `events` table are not
   altered; legacy rows are projected as `Provenance::Legacy` with no tier.
2. **Identity and duplicates.** `report_id` is a producer-assigned idempotency key,
   unique per project database. Identical content under an existing id is an
   acknowledged duplicate (no append); different content is a rejected conflict.
   Comparison uses canonical JSON values.
3. **Modes.** Stored records are `real` or `simulation`. Replay is a view mode
   only and never stored. Simulation records must use `assistant_report` and carry
   no evidence.
4. **Control requests have an origin, not a tier.** Source tiers classify how
   execution activity was captured; a client request is not such evidence. A
   `ControlRequest` carries `origin` (`cli`/`mcp`/`desktop`/`terminal`).
   `delivered` must be reported by a `hook`; `acknowledged`/`declined` and
   `outcome_observed` are separate reports correlated by `request_id`.
5. **Lost contact is coverage.** `contact_lost` bodies never change run/node
   lifecycle state.
6. **Worker summary v1** (`schemas/worker-summary.v1.schema.json`) requires
   `task_id` (nullable when no task was startable), `status`, `checks`, `docs`,
   `files_changed`, `base_commit`, `branch`; success/failure consistency rules are
   in both schema and Rust. A summary report must match its task cycle's task,
   base commit and branch.

**Alternatives considered:** adding nullable provenance columns to `events`
(rejected: invites implied provenance on legacy rows and mixes two contracts);
content hashes as identity (rejected: a retry with changed content would become a
second record instead of a conflict); a fifth `client` tier for requests
(rejected: DEC-017 tiers describe evidence capture); storing `replay` as a mode
(rejected: replay is read-only).

**Tradeoffs:** Two record stores until projections unify them (FOUND-900).
Producers must generate stable report ids. Some cross-field rules (summary/cycle
equality, unique coverage capability) live only in Rust validation.

**Follow-up implications:** FOUND-900 implements the transactional append
(sequence allocation, duplicate classification, WAL) and merged legacy/report
projections. FOUND-903 emits `RedactionGap` records. ADAPT-901 maps hook and
transcript capture to tiers and coverage. ADAPT-900 requests worker summaries with
the v1 schema. Breaking changes require a new schema version file.

## DEC-019 — Shared recording service and merged record view (FOUND-900)

**Date:** 2026-12-04

**Status:** accepted; implemented in `crates/persistence/src/recording.rs`.
CLI/MCP surfaces that call it remain pending (FOUND-901, FOUND-902).

**Context:** DEC-017/DEC-018 require multi-process writers without a daemon,
idempotent appends, gapless per-run order and one view over legacy desktop
events and new reports. Open points were where the service lives, how the two
stores are ordered relative to each other, how followers resume, and whether
derived projections are stored.

**Decision:**

1. **Location.** `persistence::recording::Recorder` is the transport-independent
   service (no Tauri, display or executor dependency). No new crate: the
   persistence crate already has no desktop dependency.
2. **Write coordination.** `Db::open` sets a 10 s busy timeout, `journal_mode=WAL`
   and `synchronous=NORMAL` for every file database (desktop included), and
   applies migrations inside one IMMEDIATE transaction so simultaneous first
   opens migrate once. `append_report` validates, then in one IMMEDIATE
   transaction classifies `report_id` (DEC-018) and inserts at
   `MAX(sequence)+1` for the run. Invalid reports and conflicts write nothing;
   identical retries return `Duplicate` with the stored sequence.
   `create_control_request` follows the same identity rules keyed by `request_id`.
3. **Merged view.** `run_records` returns legacy `events` rows (provenance
   `legacy`) first, then `reports` rows (provenance = source tier). The stores
   keep independent sequences; no cross-store interleaving is inferred from
   timestamps, and no v1 producer writes both stores for one run.
   `RecordCursor { legacy, report }` is the durable backfill-then-follow position.
4. **Projections are derived on read.** `inspect_run` computes latest coverage per
   capability, `contact_lost_since` (set while the latest reports are
   `contact_lost`; any later report clears it) and pending control requests
   (no `declined`/`outcome_observed` report yet). Nothing derived is persisted,
   so a rejected append cannot leave a partial projection, and reopening the
   database never resolves, retries or dispatches anything.

**Alternatives considered:** a new `recording` crate (deferred until CLI/MCP need
a separate dependency surface); interleaving legacy and report rows by timestamp
(rejected: producer clocks are not replay order); materialized projection tables
(rejected for now: extra write paths that could diverge from the log); retrying
`SQLITE_BUSY` in application code (unnecessary with busy timeout + IMMEDIATE).

**Tradeoffs:** Projections re-read every report of a run; large runs will need
indexed or cached projections later. WAL adds `-wal`/`-shm` side files next to the
database and requires a local filesystem (not network shares).

**Follow-up implications:** FOUND-901/FOUND-902 expose `Recorder` through CLI and
MCP. FOUND-903 redacts before calling `append_report`. The desktop still writes
legacy events through `EventRepository` and does not use `Recorder` until its
migration task. Breaking projection changes need no migration (nothing stored).

## DEC-020 — Ingest-time redaction, capture policy and retention prune (FOUND-903)

**Date:** 2026-12-04

**Status:** accepted; implemented in `crates/persistence/src/redaction.rs` and
`recording.rs`, migration `003_retention_prunes.sql`.

**Context:** DEC-017 §7 requires redaction before persistence, typed gaps,
opt-in transcript capture, configurable retention with an explicit prune, and
redacted exports. DEC-019 left open whether redaction runs in each transport or
in the shared service, where the policy lives, and what a prune removes.

**Decision:**

1. **Location.** `Recorder::append_report` sanitizes a copy of every report with
   the project policy, then validates, classifies identity and stores the
   redacted form. Transports cannot bypass it. `export_run` re-applies the pass
   with the current policy, including to legacy event payloads (gaps returned as
   `legacy_redactions`, since legacy rows have no envelope).
2. **Rules.** Strings under `/body` and `/coverage` only (identity, owner and
   task-cycle fields are structural). Values inside `env`/`environment`/`env_vars`
   objects are always removed; literal values (8+ bytes) of process environment
   variables with sensitive names (`TOKEN`, `SECRET`, `PASSWORD`, `API_KEY`,
   `AUTH`, ...) are removed anywhere (`environment_value`, rule `env.<NAME>`).
   Project path globs match `path`/`file`/`file_path` keys and remove every
   sibling string (`path_glob`). Built-in patterns (private keys, GitHub, AWS,
   `sk-` API keys, Slack, Google, JWT, bearer, URL credentials, secret
   assignments) and project regexes follow. Matches become `[redacted]`; each
   rule/field pair adds one gap with byte count and rule id, never the text.
3. **Policy storage.** `CapturePolicy { full_transcript, retention_days,
   user_patterns, path_globs }` in settings key `capture_policy`, read on every
   append so all processes share it. Defaults: transcript content off, keep
   forever. `set_capture_policy` compiles rules first and rejects invalid ones.
4. **Transcripts.** With capture off, transcript-tier activity payloads are
   replaced by `{}` and `transcript` coverage is set to `partial` with a reason.
   No new `RedactionReason` is introduced (no wire schema change).
5. **Prune.** `prune(now)` is refused without `retention_days`. Otherwise one
   IMMEDIATE transaction deletes `reports` and `control_requests` rows of runs
   whose newest record is older than the cutoff (runs are never partially
   pruned, keeping sequences gapless) and inserts a `retention_prunes` row plus
   `pruned_runs` rows, even when nothing expired. `inspect_run.pruned_by` and
   `export_run.pruned_by` surface it. Legacy `events`/`runs` rows are untouched.

**Alternatives considered:** redacting in each CLI/MCP/hook adapter (rejected:
bypassable and duplicated); a new `capture_disabled` redaction reason (rejected:
schema change; coverage already expresses missing capture); row-level prune by
age (rejected: breaks gapless per-run order); recording prunes as run reports
(rejected: prunes are project-scoped and the run's reports are being deleted).

**Tradeoffs:** Pattern redaction can miss unknown secret shapes and can remove
benign text (e.g. long `*_token` assignments). Identity comparison uses the
redacted form, so a retry after a policy change may be a `Conflict`. Prune
reads every report timestamp; large databases will need an index later.
Prune is an explicit exception to append-only storage, bounded by policy.

**Follow-up implications:** FOUND-901/FOUND-902 expose policy get/set, prune and
export via CLI/MCP. ADAPT-901 should pass harness environment values to
`Recorder::with_env_values` when the hook process environment differs from the
harness's. Legacy desktop event redaction at ingest waits for the desktop
migration to `Recorder`.

## DEC-021 — Headless `pigeoncoop` CLI contract and pinned run owner (FOUND-901)

**Date:** 2026-12-04

**Status:** accepted; implemented in `crates/cli` (package `pigeoncoop-cli`,
binary `pigeoncoop`) and `crates/persistence/src/recording.rs`.

**Context:** FOUND-901 requires concrete CLI command names, a machine-output and
error contract, a hook-handler entry point, stable reconnect cursors, and control
requests that never claim execution. DEC-019 provided the shared `Recorder` but
no way to associate a run with its owner beyond each report's envelope, and did
not stop a second session from reporting into an existing run.

**Decision:**

1. **Crate and name.** New workspace crate `crates/cli` with binary `pigeoncoop`
   (DEC-017 allows new entry points to use the product name). Dependencies are
   the shared Rust crates only; no Tauri, WebKit, display or TTY handling. Argument
   parsing is hand-written to avoid a new dependency.
2. **Output contract.** Each invocation writes exactly one JSON line to stdout:
   `{"cli_output_version":1,"ok":true,"command":"<group sub>","data":...}` or
   `{"cli_output_version":1,"ok":false,"command":...,"error":{"code","message","details"?}}`.
   Diagnostics (database path, error text, usage) go to stderr only. Exit codes:
   0 ok; 1 `internal`; 2 `usage`; 3 `invalid_input`/`workflow_invalid`;
   4 `conflict`; 5 `not_found`/`no_retention_policy`.
3. **Database.** `--db PATH`, else `$PIGEONCOOP_DB`, else
   `./.pigeoncoop/recording.db` (parent created on demand). Every invocation
   opens it directly (DEC-017 WAL + busy timeout). The default path moves with
   the TEST-900 packaging/rename work if that task changes data locations.
4. **Pinned run context.** The first report of a run pins owner (harness +
   `session_id`), `workflow_id`, `workflow_revision` and mode. `append_report`
   rejects later reports that differ (`RecordError::RunContextConflict`, CLI
   `conflict`), inside the append transaction. Worker sessions report under the
   owner `session_id` with `worker_session_id`. `run open` appends an
   `activity` report `recording.opened` (report id `recording.opened:<run_id>`)
   and is idempotent for the same owner.
5. **Hook handler.** `pigeoncoop hook --harness H` reads the harness payload from
   stdin, takes `session_id`/`hook_event_name` from it (flags override), appends a
   `hook`-tier activity `hook.<event>` to the session's most recent run, records
   `delivered` once per pending request (deterministic id
   `control-delivered:<request_id>`), and returns pending requests. A session
   with no recorded run returns `recorded:false` with exit 0, so unrelated
   sessions are not broken. Translating pending requests into harness
   block/continue responses is the ADAPT-901 capture profile's job. Default hook
   report ids are random (`hook:<uuid>`); profiles pass `--report-id` when the
   harness payload offers a stable identity.
6. **Cursors.** `run history` takes and returns `LEGACY:REPORT` cursor strings
   (last-seen sequences of `RecordCursor`); `may_have_more` is true for a full page.
7. **Control requests.** `control request` stores a request (origin `cli`) for the
   run's pinned owner and returns `state: "requested"` only. `control report` is
   restricted to the owner session and phases `acknowledged`, `declined` and
   `outcome_observed` (source `assistant_report`); `delivered` comes only from the
   hook handler. Nothing in the CLI starts, resumes or replaces an agent.

**Alternatives considered:** clap (rejected for now: new dependency, not in the
offline registry); NDJSON streaming output (rejected: one document per call is
simpler for skills and hooks; `follow` can be added later on the same cursor);
owner association by environment variables only (rejected: hooks receive the
session id in their payload, and the database is the shared source); owner
conflict checks only in the CLI (rejected: racy and bypassable by MCP).

**Tradeoffs:** A session's hooks attach to its most recently active run, so one
session driving two runs concurrently is not distinguished (v1 cycles are
sequential). Random default hook ids make harness redelivery appear as new
records unless the profile supplies `--report-id`. `run list` scans reports.

**Follow-up implications:** FOUND-902 exposes the same operations over MCP with
origin `mcp`. ADAPT-901 wraps `pigeoncoop hook` per harness and maps pending
requests to block decisions. Workflow registration/import into SQLite is not a
CLI command yet; `workflow validate` checks a definition file only.

## DEC-022 — Isolated mock simulation driver and store (ENGINE-900)

**Date:** 2026-12-04

**Status:** accepted; implemented in `crates/simulation`. CLI/MCP commands that
expose it are not added yet.

**Context:** DEC-014 lets Rust drive explicit mock steps for routing, review,
retry and bound tests, provided the driver has no path to real executors or
project writes, uses isolated storage and never turns mock decisions into real
approvals or predictions. The existing `ExecutionDriver` dispatches through an
injected `NodeExecutor`, schedules from a `HashMap` (non-deterministic order for
parallel branches), cannot re-dispatch retry-scheduled nodes and reads the wall
clock for `max_runtime_ms`.

**Decision:**

1. **Shared semantics, own loop.** `simulate_workflow` reuses
   `WorkflowValidator`, `RunCoordinator` (run/node state machines, events,
   `max_steps` and review handling), `handle_review_decision` and `apply_routing`
   (made `pub` in `core_engine::execution`). Its loop dispatches one node per
   step by position in `WorkflowDefinition::nodes` and re-dispatches
   retry-scheduled nodes. `max_runtime_ms` is not simulated (logical time).
2. **Explicit outcomes.** A `MockScript` lists per-node outcomes
   (`succeed{output?}`, `fail`, and review-only `approve`/`reject`/`retry`).
   Unscripted nodes succeed; an unscripted review gate stops the simulation
   (`awaiting_mock_review`) instead of auto-approving.
3. **Task bounds.** `simulate_task_loop` mocks the ralphloop: first startable
   task in board order per cycle, explicit non-zero `max_tasks`/`max_iterations`
   required, stop on bound, no startable task, failure, blocked, no progress or
   malformed summary. Its trace uses `simulation.loop.started`,
   `simulation.task_cycle.started|finished` and `simulation.loop.stopped`
   activity types with no `task_cycle` worktree reference (none exists).
4. **Determinism.** Callers pass a `SimulationContext` (simulation run id,
   requesting owner, logical clock origin). Traces drop coordinator event ids and
   wall-clock timestamps; report ids are `sim:<run_id>:<nnnnnn>` and
   `produced_at = origin + n ms`, so re-recording is an idempotent duplicate.
5. **Isolated store.** `SimulationStore::open` marks a database with setting
   `pigeoncoop.store_kind = "simulation"` and refuses databases with real runs
   or another marker. It records traces through the shared `Recorder` as
   `mode: simulation`, `source: assistant_report` activity reports and replays
   them read-only. No control request is ever created; mode pinning (DEC-021)
   stops a simulated run from continuing as a real run.
6. **Isolation enforcement.** The crate has no `runtime-adapters`, tokio,
   process, network or filesystem dependency; tests check manifests and sources
   and run harmful node commands against a temporary repository and a loopback
   probe, asserting no change and no connection.

**Alternatives considered:** a mock `NodeExecutor` in the existing
`ExecutionDriver` (rejected: nondeterministic order, no retry re-dispatch,
wall-clock guardrail, async runtime); a separate `simulations` table in the
project database (rejected: storage separation is clearer as a distinct
database and needs no migration); `task_cycle` refs with placeholder worktrees
for mocked cycles (rejected: would imply a real branch/commit).

**Tradeoffs:** Scheduling is serial, so parallel-branch interleavings are not
explored. The project-side `Recorder` still accepts `simulation` reports
(DEC-018); separation relies on callers using `SimulationStore`. Simulated
traces carry engine payload vocabulary only, with mode as the marker.

**Follow-up implications:** CLI/MCP simulation commands and the default
application-owned simulation database path belong with FOUND-902/TEST-900.
Viewers label stored simulation runs from `RunContext.mode`.

## DEC-023 — MCP stdio server over the shared CLI dispatcher (FOUND-902)

**Date:** 2026-12-04

**Status:** accepted; implemented in `crates/cli/src/mcp.rs` (`pigeoncoop mcp`).
Contract in INTEGRATION_CONTRACT.md §13.

**Context:** FOUND-902 requires an MCP entry point using the same domain services
and recording identities as the CLI, protocol-clean stdio, a pinned and checked
protocol version, reconnects that neither adopt ownership nor duplicate reports,
and tools that keep control requests, acknowledgments and outcomes distinct. No
MCP crate is used in the workspace, and the needed surface (initialize, ping,
tools/list, tools/call over stdio) is small.

**Decision:**

1. **Hand-written stdio JSON-RPC, no SDK.** Synchronous newline-delimited
   JSON-RPC 2.0 with `serde_json`; no async runtime or new dependency.
2. **Pinned version.** Target MCP specification `2025-11-25`; `2025-06-18` is also
   accepted because the used subset is unchanged. Other requested versions are
   answered with `2025-11-25` per the spec's negotiation rule. Requests other than
   `ping` before `initialize` are refused.
3. **One dispatcher.** Each MCP tool is a typed input schema over one CLI command.
   Arguments are translated to the command's argv (`--flag=value`, server-fixed
   `--db`) and stdin, and executed by `run_as` with `RequestOrigin::Mcp`. The tool
   result's `structuredContent` is the CLI output envelope; `isError` mirrors
   `ok: false`. The hook handler stays CLI-only.
4. **Stateless connections.** The server stores no run/owner/session identity
   between calls; ownership comes only from pinned run contexts (DEC-021) and
   deduplication from `report_id` (DEC-018).
5. **Single binary.** `mcp` is a subcommand of `pigeoncoop` rather than a separate
   binary, so harness configuration and database resolution match the CLI.

**Alternatives considered:** the `rmcp` SDK (rejected for v1: async runtime and a
larger dependency surface for four methods; reconsider if resources, HTTP or the
tasks extension are needed); refactoring every command into typed service
functions shared by both front ends (deferred: larger change with no behavioral
gain now; argv translation keeps one validated path); a separate `pigeoncoop-mcp`
binary (rejected: duplicate packaging and db resolution).

**Tradeoffs:** Tool argument errors are reported with CLI vocabulary (`usage`) and
some messages name CLI flags. Each call reopens the database (cheap with WAL; no
long-lived connection to invalidate on reconnect). Simulation is not exposed:
DEC-022's simulation commands and default simulation database remain with
TEST-900, which can add them to the dispatcher and gain MCP tools by adding a
table entry.

**Follow-up implications:** ADAPT-901/900/902 configure harnesses with
`pigeoncoop mcp`; new CLI commands become MCP tools by adding a `TOOLS` entry;
moving to a newer MCP revision updates `MCP_PROTOCOL_VERSION` and §13.

## DEC-024 — Cedar Index workspace studies (UX-900, 2026-12-07)

**Context**

The user explicitly moved UX-900 ahead of ADAPT-900, overriding DEC-017's
sequencing for this design task. They retained the V2 character and reviewed
the courtyard direction, the evidence panes and the paper handoff. Failure
and stale contact needed different cues inside the scene itself.

**Decision**

Use a square-aligned courtyard and readable controls built around recorded
evidence. Store character, station, scenery and ground tile studies as separate
alpha PNGs, and compose only the stations relevant to the selection. Give
single-task layouts more inspector width and expand the courtyard for additional
session positions. Default to the paper handoff as a presentation of a reported
action. Use distinct scene cues for check failure, unknown owner contact, review
waiting, replay and simulation, with persistent labels across clients.

Follow the [first UX-900 draft](../assets/concepts/ux-900-draft/interaction-clip-keyposes.png)
for compact proportions, fine stepped outlines and layered shading, per the
user's 2026-12-07 preference. Start with 48 px logical characters on 16 px tiles
at integer zoom, using 64 px for close pair framing when gestures need more room.
At 80×24, show
one optional terminal glyph row in overview when space allows. Hide it in
command focus or on demand with `g` and retain explicit identity/action text.

**Alternatives and tradeoffs**

A permanent four-desk map was easy to memorize but gave inactive stations the
same emphasis as active work. Independent assets and dynamic layouts preserve
space for evidence and active sessions, with a cost in composition and attention
to stable positions. The strict 32 px low-resolution study gave paths and
labels more room, but simplified the original shading and silhouettes too far
for the user. At the same 2× zoom, 48 px preserves more of the draft detail
in the ordinary courtyard. A 64 px close-up makes the paper and gestures more
legible at the cost of scene space. Always-on terminal glyphs would reserve
height even during output inspection. Text alone would remove the compact
overview identity.

**Follow-up**

[UX-900 studies](../assets/concepts/ux-900/README.md) are the design reference.
UI-RUN-902 authors and registers the test atlas, checks walking contact and
handoff offsets in motion, and tests interruption, seek and fallback behavior.
Native Windows and Linux viewer verification remain implementation work.
Assistant execution, persisted run state and DEC-016's scoped renderer baseline
continue under their existing contracts.

## DEC-025 — Deterministic Cedar Index handoff playback (UI-RUN-902, 2026-12-08)

**Context**

DEC-016 established the WSL viewer baseline. UX-900 established the character
and paper-handoff direction. UI-RUN-902 trials a registered pair with a replay
cursor that can jump across an interaction or an interruption.

**Decision**

Keep the prototype's choreography in a small native/WASM Rust sampler. Given
fixture observations and a cursor, it samples visits, sole-aligned movement,
paired frames and static fallbacks. Recorded status, report and contact project
directly from the observations. The browser selects the sampled atlas frame
with PixiJS 8.22 `AnimatedSprite.gotoAndStop` and draws via CanvasRenderer.
Auto-update is disabled. The same pose data can drive a direct Canvas
adapter, a native renderer or a terminal phase and evidence line.

The native/WASM sample carries a typed cue for each actor, along with replay
mode and motion preference. Lost contact marks S-01 with `?` and desaturation
while W-02 settles. Cancellation marks a muted W-02 with `×`. A superseding
report marks W-02 with `NEW`. The Canvas adapters render these choices plus
the replay border, cursor plate and reduced-motion plate. The terminal has
corresponding cells and text. Cue selection changes only the presentation.

**Alternatives and tradeoffs**

Pixi's sprite helper handles texture selection. Letting it advance on its own
clock would require reconstructing clip phase and coordination across both
actors on each seek. Macroquad's experimental helper can select the same
registered grid rectangles in a native unit test. Its fixed-FPS animation
description would need external timing for the unequal pose holds. The Rust
sampler keeps both adapters on one timeline at the cost of maintaining the pose
durations, support-sole offsets and interruption logic together. Inspector
text alone left the three interrupted scenes visually alike. Static badges
make them distinct at a fixed cursor and preserve readable text equivalents.

Continue using the DEC-016 webview path for this prototype. Its evidence controls
fit alongside the canvas and WASM samples within the drawing process. A native
Rust surface can avoid the webview and draw the same rectangles. It would need
its own window/input integration or an explicit desktop embedding design.
The earlier lab exercised native Macroquad and Pixi Canvas in the Linux Tauri
shell. This pair adds native Linux sampler and rectangle checks.

**Follow-up**

The first 12 captures confirmed gait, facing and paper alignment. The scene cues
were recaptured with the same shot list on 2026-12-08 and reviewed: stale,
cancelled, superseded and reduced-motion presentations and the replay framing
are distinct at scene scale. Native Windows execution, platform input/DPI
and production integration remain follow-up work. This decision covers the
prototype playback boundary. Production renderer and game-framework decisions
remain outside UI-RUN-902.

## Open implementation details

The accepted product direction is settled. Exact wire names, versioned payloads,
terminal toolkit, packaging layout and per-harness hook mappings remain
implementation details to specify in their respective tasks (DEC-017 settles
harness scope, write coordination, capture sources, control delivery, worker
summaries, worktrees, redaction and naming). They must not be silently presented
as already implemented.
