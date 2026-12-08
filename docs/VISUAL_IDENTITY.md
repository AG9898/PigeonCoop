# Visual Identity Guide

**Accepted target (DEC-014, DEC-015, DEC-024). Implementation pending.**

## 1. Identity

PigeonCoop is a local project workflow and inspection tool used alongside a coding
assistant. Its visual identity should help developers read activity, task
dependencies, changes, evidence, and interventions quickly.

The new direction is a **pixel-character workspace**: small bit/pixel characters
make agents and their activity recognizable within a working project. Design a
new interface, composition, and asset family. The existing RPG/MMO art, portraits,
sprites, fantasy chrome, and backdrops are retired design inputs; do not recolor
them or use them as new-UI fallback art. Earlier pigeon sprites and procedural
city assets are not a ready-made substitute either.

The visualizer still explains project work, evidence, intervention, and replay.
Pixel characters give that work identity without replacing technical vocabulary,
readable controls, or recorded state.

### Character and workspace vocabulary

- A character represents an identified assistant/worker session. A fresh worker
  cycle keeps its own identity; do not imply one persistent worker did all tasks.
- A station represents a task/phase context, such as planning, working, checking,
  or review. It does not create a new workflow node type.
- Dependencies and routing are explicit relationships, not guessed paths through
  a decorative room. Default connections appear as one agent visiting another:
  approach, face the other character, interact, then settle. Stations/props are
  optional. Selection/diagnostic inspection reveals the exact underlying graph;
  spatial moves and animation are presentation only.
- Selecting a character/station reveals its task/run/evidence. State labels and
  unknown/stale coverage remain readable without animation.
- More characters do not grant permission to spawn workers or change the
  template's one-worker-per-cycle execution contract.

Use the original V2 human worker silhouette with tousled chestnut hair, rolled
teal sleeves and a tan satchel. The Cedar Index owner has a high dark bun with
amber tie, green vest and cream sleeves. The second worker uses short curls and
ochre workwear. A session ID and role carry identity even if multiple sessions
reuse the same silhouette. The
[retained V2 concept](../assets/concepts/pigeoncoop-character-v2-draft.png)
and [UX-900 asset manifest](../assets/concepts/ux-900/README.md) document lineage.

Use elevated three-quarter top-down framing with square-aligned terrain and
horizontal furniture fronts. Follow the [first UX-900 draft](../assets/concepts/ux-900-draft/interaction-clip-keyposes.png)
for compact proportions, fine stepped outlines and layered hair and clothing
shading. The user's 2026-12-07 review favored this level of detail over the
strict low-resolution study. Start with 48 px logical character height on
16 px tiles and use 64 px for a focused pair when gestures need more room.
Use nearest-neighbor sampling at integer zoom and position art on whole pixels.
Keep scenery simple with oatmeal paving, muted sage greens and timber. Preserve
transparent silhouettes and sort depth by the ground anchor.

Production assets target sprite-sheet/atlas playback: idle, walking and
interaction clips with consistent frame bounds, foot anchors, facing, timing and
interaction offsets. Keep identity stable across clips. A Rust visual runtime
can sample clips independently of desktop drawing; terminal equivalents preserve
the visit/interaction meaning without raster playback. Walking does not prove
routing, communication, work starting or completion.

## 2. Information hierarchy

1. Project/task/run identity and current recorded state.
2. Current operation, blocking reason, review request, or failure.
3. Evidence: changed files, checks, artifacts, prompts, commands, and output.
4. Timing, source, ownership, recording coverage, and other supporting context.

Keep workflow structure, task dependencies, and file changes visually distinct.
Topology helps explain relationships; it should not compete with evidence or
become the mandatory entry point for every action.

## 3. Shared semantics

Use text labels plus consistent status accents across desktop and terminal:

| Meaning | Presentation |
|---|---|
| Active recorded operation | restrained active accent + label |
| Human attention / blocked work | amber + specific reason |
| Recorded success | green + source/evidence context |
| Recorded failure | red + failure detail |
| Cancelled / skipped | neutral treatment + explicit label |
| Missing/stale coverage | separate warning/unknown cue, not a terminal status |
| Pending control request | pending label, distinct from acknowledgment/outcome |
| Simulation / replay | persistent explicit mode label |

The scene marker reinforces the text label. Mode markers stay visible alongside
state or coverage cues, since replay and simulation can show their own failures.

| Situation | Desktop text | Scene cue | Terminal text |
|---|---|---|---|
| Running, reported handoff | `REAL` · `Running · Handoff reported` | Worker carries paper toward facing receiver. | `[REAL]` · `Running` · `Handoff reported to S-01` |
| Review waiting | `Review waiting` · `Review requested` | Hold the sheet at Review with an amber pause marker. | `[REAL]` · `Waiting` · `Human review requested` · `Pending decision` |
| Recorded check failure | `Failure` · `Check failed` plus exit code | Worker stands stopped at Check with a red exclamation plate. | `[REAL]` · `Failed` · `FAIL (exit 101)` |
| Stale owner contact | `Stale contact` · `S-01 contact unknown` · `Last recorded: Running` | Grey owner with a question marker. The visitor settles at its interrupted position. | `S?` · `Owner contact unknown` · `Last recorded: Running` · `Current outcome unknown` |
| Observed cancellation | `Visit cancelled` | Muted visitor at its interrupted position with a neutral × badge. | `Wx` · `Visit cancelled` |
| Superseding report | `Visit superseded by a new report` | Visitor at its interrupted position with a NEW badge. | `W+` · `Visit superseded by a new report` |
| Replay | `REPLAY` · `14:04 Patch` · `Before handoff` | Historical placement with a blue frame and in-scene time plate. | `[REPLAY]` · `Snapshot at Patch` · `Read-only` |
| Simulation | `SIMULATION` · `Mock outcome` | Mock plate, violet dashed scene frame and fixture markers on actors. | `[SIMULATION]` · `Mock events` · `MOCK PASS` |
| Reduced motion / missing art | Keep mode and state labels, plus fallback reason when relevant. | Instant pose with a REDUCED MOTION plate, or neutral token with session ID and role for missing art. | `[RM]` · `Reduced motion`. Keep mode, state and role text for a missing-art fallback. |

Do not invent percentages, confidence, token totals, or health bars where the
source has not supplied measurable data. Animation may indicate an active
recorded operation; it cannot prove liveness after contact is lost.

## 4. Desktop direction

Build a fresh workspace composition rather than reskin the current node editor.
Pair crisp pixel characters and compact task/phase stations with readable normal
interface typography and evidence panels. Use intentional pixel grids and integer
art scaling where practical; do not pixelate output, diffs, labels, or the entire
webview. Pixel styling does not require a game engine or new desktop renderer.

Use restrained surfaces, readable contrast, compact but comfortable density,
stable selection, familiar controls, clear typography, and limited motion.
Use Inter or system sans for navigation, headings and labels, and IBM Plex Mono
or system monospace for paths, IDs, commands and output. Keep readable text and
focus rings in the UI layer, with status labels and markers above scene pixels.

Support keyboard focus and non-color state cues. Avoid ornamental borders,
large atmospheric artwork, or a required full-screen canvas obscuring work.
Choose detailed palette, spacing, and component tokens in the implementation
design pass; this document does not imply a new theme has shipped.

## 5. Terminal direction

The 80×24 workspace shows an optional single character-glyph row when space
allows, and gives those rows to evidence in command focus or tighter layouts.
Offer `g` to hide/show the row. Plain ASCII tokens like `[w] W-02` and text
such as `S-01 Owner` preserve identity alongside status and action. See
[Design Specification](DESIGN_SPEC.md#5-simplified-terminal-workspace) for
keyboard and responsive behavior.

Use layouts that remain legible in native Windows and Linux terminals. Provide
text labels, keyboard hints, truncation/wrapping rules for long paths, and
scrollable details. Handle terminal resizing and reduced color capability.
Avoid relying on emoji, wide glyphs, or exact font metrics to convey state.

The full-screen terminal workspace is optional. CLI structured output and MCP
protocol streams contain no decorative styling or terminal control sequences.

## 6. Existing assets and verification

Artwork under apps/desktop/public/assets/command-deck/ and
assets/generated/command-deck/ is retired from the new design. Older public
sprite/backdrop assets and procedural city/pigeon renderers are also legacy,
not replacement-UI fallbacks. Files remain solely to keep the current app working
until replacement. Remove active imports/deployed legacy art during migration;
handle source/archive cleanup explicitly. This doc pass deletes no assets.

The built-in ImageGen cutouts in `assets/concepts/ux-900/` separate actors,
desks, plants, tree, rocks and tiles. Compositions position and scale each
independently. Desks can be omitted, swapped or repositioned with the
selected phase while selection and evidence remain stable. If poses are
unavailable, use instant placement with static art. If art is missing, use
neutral labeled tokens, and if the scene is unavailable, expose the same
selected session, action and state as text alongside the evidence.
UI-RUN-902's [registered test atlas](../experiments/renderer-lab/assets/ux-900/manifest.json)
uses the UX-900 worker and steward concept crops with 48 px opaque character
height on a 16 px scene grid. It provides east-facing giver and west-facing
receiver poses for one encounter. Opposite facings, additional gaits and
production-quality animation still require authored frames.

Check desktop and terminal layouts using real project names, long paths, dense
task lists, failed checks, lost owner contact, and missing artifacts. Record
native Windows and Linux verification separately. Semantics must match across
clients even when their layouts differ. Include reduced-motion/static characters,
missing-new-art text fallbacks, small terminal sizes, and ASCII-only rendering.
Old RPG art must not reappear when new art is missing.
