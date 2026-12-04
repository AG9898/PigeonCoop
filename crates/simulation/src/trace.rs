// Deterministic simulation trace and its read-only projection.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use event_model::event::RunEvent;
use event_model::report::OwnerIdentity;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use workflow_model::run::{NodeStatus, RunStatus};

/// Caller-supplied identity for one simulation. Supplying the id and a logical
/// clock origin keeps the trace and its stored reports byte-for-byte
/// reproducible: re-recording the same fixture is an idempotent duplicate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimulationContext {
    /// Run id of the simulated run. Never shared with a real run.
    pub simulation_id: Uuid,
    /// Assistant session (or tool) that requested the simulation.
    pub owner: OwnerIdentity,
    /// Logical clock: the n-th entry is stamped `clock_origin + n ms`. No wall
    /// clock is read, so simulated time never implies real duration.
    pub clock_origin: DateTime<Utc>,
}

/// One simulated transition, using the engine event vocabulary
/// (EVENT_SCHEMA.md §3) or the `simulation.*` task-loop types.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraceEntry {
    pub event_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_id: Option<Uuid>,
    pub payload: serde_json::Value,
}

impl TraceEntry {
    /// Drop the volatile envelope fields (event id, wall-clock timestamp) that
    /// the coordinator generates; event type, node and payload are deterministic.
    pub(crate) fn from_event(event: &RunEvent) -> Self {
        Self { event_type: event.event_type.clone(), node_id: event.node_id, payload: event.payload.clone() }
    }
}

/// Ordered, deterministic record of one simulation. Always `mode: simulation`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimulationTrace {
    pub run_id: Uuid,
    pub workflow_id: Uuid,
    pub workflow_revision: u32,
    pub entries: Vec<TraceEntry>,
}

/// Run/node state reconstructed from trace entries alone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraceProjection {
    /// `None` until the trace contains a run lifecycle event.
    pub run_status: Option<RunStatus>,
    pub node_status: BTreeMap<Uuid, NodeStatus>,
}

impl SimulationTrace {
    /// Rebuild run and node state from the entries. `node_ids` start `Ready`
    /// (the state the driver initialises them to); nodes never touched stay so.
    pub fn project(&self, node_ids: impl IntoIterator<Item = Uuid>) -> TraceProjection {
        let mut node_status: BTreeMap<Uuid, NodeStatus> =
            node_ids.into_iter().map(|id| (id, NodeStatus::Ready)).collect();
        let mut run_status = None;
        for e in &self.entries {
            if let Some(s) = run_status_for(&e.event_type) {
                run_status = Some(s);
            }
            if let (Some(id), Some(s)) = (e.node_id, node_status_for(&e.event_type)) {
                node_status.insert(id, s);
            }
        }
        TraceProjection { run_status, node_status }
    }
}

fn run_status_for(event_type: &str) -> Option<RunStatus> {
    Some(match event_type {
        "run.created" => RunStatus::Created,
        "run.validation_started" => RunStatus::Validating,
        "run.validation_passed" => RunStatus::Ready,
        "run.started" | "run.resumed" => RunStatus::Running,
        "run.paused" => RunStatus::Paused,
        "run.succeeded" => RunStatus::Succeeded,
        "run.failed" | "run.validation_failed" => RunStatus::Failed,
        "run.cancelled" => RunStatus::Cancelled,
        _ => return None,
    })
}

fn node_status_for(event_type: &str) -> Option<NodeStatus> {
    Some(match event_type {
        "node.queued" | "node.retry_scheduled" => NodeStatus::Queued,
        "node.started" => NodeStatus::Running,
        "node.waiting" => NodeStatus::Waiting,
        "node.succeeded" => NodeStatus::Succeeded,
        "node.failed" => NodeStatus::Failed,
        "node.cancelled" => NodeStatus::Cancelled,
        "node.skipped" => NodeStatus::Skipped,
        _ => return None,
    })
}
