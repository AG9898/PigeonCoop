// simulation: isolated mock-only workflow simulation (ENGINE-900, DEC-022).
//
// Rust drives explicit mock steps here; nothing else in PigeonCoop dispatches
// work on its own (CLAUDE.md §2). The driver reuses the engine's validator,
// run/node state machines, coordinator events and router semantics, but every
// node outcome and review decision comes from an explicit `MockScript`. There is
// no executor path: this crate does not depend on `runtime-adapters`, spawns no
// processes, opens no sockets and never reads or writes the selected repository
// (`tests/isolation.rs`).
//
// Output is a deterministic `SimulationTrace`. `SimulationStore` persists traces
// as `mode: simulation` reports in a dedicated simulation database and replays
// them read-only. Simulated approvals are never control requests or human
// approvals, and no result is a prediction of real edits, cost or success.

pub mod store;
pub mod task_loop;
pub mod trace;
pub mod workflow;

pub use store::{SimulationStore, StoreError, SIMULATION_STORE_KIND, STORE_KIND_SETTING};
pub use task_loop::{simulate_task_loop, LoopBound, LoopStop, MockCycleOutcome, MockTask, TaskLoopSpec};
pub use trace::{SimulationContext, SimulationTrace, TraceEntry, TraceProjection};
pub use workflow::{
    simulate_workflow, MockNodeOutcome, MockScript, SimulationError, SimulationStop,
    WorkflowSimulation, SIMULATION_WORKSPACE,
};
