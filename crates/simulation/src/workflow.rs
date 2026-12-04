// Mock-only workflow driver (ENGINE-900).
//
// Shares the engine's validator, run/node state machines, coordinator events,
// review handling and `apply_routing`, but replaces execution with explicit
// scripted outcomes. Scheduling is deterministic: one node per step, chosen by
// its position in `WorkflowDefinition::nodes`. Wall-clock limits
// (`max_runtime_ms`) are not simulated because simulated time is logical.

use std::collections::{BTreeMap, HashMap};

use core_engine::coordinator::{EventLog, RunCoordinator, StateTransitionError};
use core_engine::execution::apply_routing;
use core_engine::review::{handle_review_decision, ReviewDecision};
use core_engine::scheduler::RunScheduler;
use core_engine::state_machine::node::NodeTransitionInput;
use core_engine::state_machine::RunTransitionInput;
use core_engine::validation::WorkflowValidator;
use event_model::event::RunEvent;
use event_model::guardrail_events::GuardrailSeverity;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;
use workflow_model::node::NodeKind;
use workflow_model::node_config::NodeConfig;
use workflow_model::run::{NodeSnapshot, NodeStatus, RunInstance, RunStatus};
use workflow_model::workflow::WorkflowDefinition;

use crate::trace::{SimulationContext, SimulationTrace, TraceEntry, TraceProjection};

/// Workspace label given to simulated runs. Simulation has no workspace: it is
/// never a path, so no node event can point at a real repository.
pub const SIMULATION_WORKSPACE: &str = "simulation:no-workspace";

/// Upper bound on simulated node dispatches; a safety net, not a run limit.
const MAX_SIMULATED_DISPATCHES: usize = 10_000;

/// Explicit mock outcome for one dispatch of a node. Review decisions are only
/// valid on Human Review nodes and are simulated, never real approvals.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case", deny_unknown_fields)]
pub enum MockNodeOutcome {
    Succeed {
        /// Mock node output used by `expression` edge conditions.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output: Option<serde_json::Value>,
    },
    Fail { reason: String },
    Approve {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        comment: Option<String>,
    },
    Reject { reason: String },
    Retry {
        target_node_id: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        comment: Option<String>,
    },
}

impl MockNodeOutcome {
    fn is_review_decision(&self) -> bool {
        matches!(self, Self::Approve { .. } | Self::Reject { .. } | Self::Retry { .. })
    }
}

/// Scripted outcomes per node. The n-th dispatch of a node uses entry n; once
/// the list is exhausted its last entry repeats. Unscripted non-review nodes
/// succeed without output. Unscripted review gates are never auto-approved:
/// the simulation stops at the gate (`SimulationStop::AwaitingMockReview`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MockScript {
    #[serde(default)]
    pub outcomes: BTreeMap<Uuid, Vec<MockNodeOutcome>>,
}

impl MockScript {
    fn outcome(&self, node_id: Uuid, dispatch: usize) -> Option<&MockNodeOutcome> {
        let list = self.outcomes.get(&node_id)?;
        list.get(dispatch).or_else(|| list.last())
    }
}

/// Why the driver stopped. Only `Completed` means the run reached a terminal
/// lifecycle state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "stop", rename_all = "snake_case")]
pub enum SimulationStop {
    Completed,
    /// A review gate is waiting and the script supplies no decision for it.
    AwaitingMockReview { node_id: Uuid },
    /// The run is still running but no node can be dispatched.
    Stalled,
    DispatchCapReached,
}

/// Result of a workflow simulation. Describes mock transitions only; it is not
/// a prediction of real agent edits, cost or success.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkflowSimulation {
    pub trace: SimulationTrace,
    /// Coordinator state at the stop point.
    pub final_state: TraceProjection,
    pub stop: SimulationStop,
}

#[derive(Debug, Error)]
pub enum SimulationError {
    #[error("workflow failed validation: {0:?}")]
    InvalidWorkflow(Vec<String>),
    #[error("invalid mock script: {0}")]
    InvalidScript(String),
    #[error("engine transition rejected: {0}")]
    Transition(#[from] StateTransitionError),
}

#[derive(Default)]
struct VecLog(Vec<RunEvent>);

impl EventLog for VecLog {
    fn append(&mut self, event: RunEvent) -> Result<(), String> {
        self.0.push(event);
        Ok(())
    }
    fn events(&self) -> &[RunEvent] {
        &self.0
    }
}

fn validate_script(workflow: &WorkflowDefinition, script: &MockScript) -> Result<(), SimulationError> {
    let kinds: HashMap<Uuid, &NodeKind> = workflow.nodes.iter().map(|n| (n.node_id, &n.node_type)).collect();
    for (node_id, outcomes) in &script.outcomes {
        let kind = kinds
            .get(node_id)
            .ok_or_else(|| SimulationError::InvalidScript(format!("unknown node {node_id}")))?;
        let review = **kind == NodeKind::HumanReview;
        for o in outcomes {
            if o.is_review_decision() != review {
                return Err(SimulationError::InvalidScript(format!(
                    "node {node_id}: review decisions are only valid on human_review nodes, \
                     and human_review nodes accept only review decisions"
                )));
            }
            if let MockNodeOutcome::Retry { target_node_id, .. } = o {
                if !kinds.contains_key(target_node_id) {
                    return Err(SimulationError::InvalidScript(format!("unknown retry target {target_node_id}")));
                }
            }
        }
    }
    Ok(())
}

/// Simulate `workflow` with explicit mock outcomes. Never invokes an executor.
pub fn simulate_workflow(
    workflow: &WorkflowDefinition,
    script: &MockScript,
    ctx: &SimulationContext,
) -> Result<WorkflowSimulation, SimulationError> {
    WorkflowValidator::new()
        .validate(workflow)
        .map_err(|errs| SimulationError::InvalidWorkflow(errs.iter().map(|e| e.to_string()).collect()))?;
    validate_script(workflow, script)?;

    let mut run = RunInstance::from_workflow(workflow, SIMULATION_WORKSPACE);
    run.run_id = ctx.simulation_id;
    run.created_at = ctx.clock_origin;
    run.constraints = workflow.default_constraints.clone();
    run.constraints.max_runtime_ms = None;

    let node_count = workflow.nodes.len() as u32;
    let mut c = RunCoordinator::new(run, VecLog::default());
    c.transition_run(RunTransitionInput::BeginValidation { node_count })?;
    c.transition_run(RunTransitionInput::ValidationPassed { node_count })?;
    for n in &workflow.nodes {
        c.node_snapshots.insert(
            n.node_id,
            NodeSnapshot { node_id: n.node_id, status: NodeStatus::Ready, attempt: 1, started_at: None, ended_at: None, output: None },
        );
    }
    c.transition_run(RunTransitionInput::Start { node_count })?;

    let order: HashMap<Uuid, usize> = workflow.nodes.iter().enumerate().map(|(i, n)| (n.node_id, i)).collect();
    let scheduler = RunScheduler::new();
    let mut dispatches: HashMap<Uuid, usize> = HashMap::new();
    let mut total = 0usize;

    let stop = loop {
        match c.run_status() {
            RunStatus::Succeeded | RunStatus::Failed | RunStatus::Cancelled => break SimulationStop::Completed,
            _ => {}
        }
        if total >= MAX_SIMULATED_DISPATCHES {
            break SimulationStop::DispatchCapReached;
        }

        // Ready nodes with finished predecessors, plus retry-scheduled (Queued) nodes.
        let mut candidates = scheduler.next_ready_nodes(workflow, &c.node_snapshots);
        candidates.extend(c.node_snapshots.values().filter(|s| s.status == NodeStatus::Queued).map(|s| s.node_id));
        let Some(node_id) = candidates.into_iter().min_by_key(|id| order[id]) else {
            break SimulationStop::Stalled;
        };
        let node = workflow.nodes.iter().find(|n| n.node_id == node_id).expect("scheduled node exists");
        let node_type = format!("{:?}", node.node_type).to_lowercase();

        if c.node_status(&node_id) == Some(&NodeStatus::Ready) {
            c.transition_node(node_id, NodeTransitionInput::Queue { node_type: node_type.clone() })?;
        }
        c.transition_node(
            node_id,
            NodeTransitionInput::Start { node_type, input_refs: vec![], workspace_root: SIMULATION_WORKSPACE.to_owned() },
        )?;

        let dispatch = dispatches.entry(node_id).or_insert(0);
        let outcome = script.outcome(node_id, *dispatch).cloned();
        *dispatch += 1;
        total += 1;

        if node.node_type == NodeKind::HumanReview {
            let reason = match &node.config {
                NodeConfig::HumanReview(cfg) => cfg.reason.clone().or_else(|| cfg.prompt.clone()),
                _ => None,
            };
            c.pause_for_review(node_id, reason)?;
            let decision = match outcome {
                None => break SimulationStop::AwaitingMockReview { node_id },
                Some(MockNodeOutcome::Approve { comment }) => ReviewDecision::Approve { comment },
                Some(MockNodeOutcome::Reject { reason }) => ReviewDecision::Reject { reason },
                Some(MockNodeOutcome::Retry { target_node_id, comment }) => {
                    ReviewDecision::Retry { target_node_id, comment }
                }
                Some(_) => unreachable!("validated by validate_script"),
            };
            handle_review_decision(&mut c, node_id, decision)?;
            if c.run_status() == &RunStatus::Running && c.node_status(&node_id) == Some(&NodeStatus::Succeeded) {
                route_or_fail(&mut c, workflow, node_id, &NodeStatus::Succeeded);
            }
            continue;
        }

        match outcome.unwrap_or(MockNodeOutcome::Succeed { output: None }) {
            MockNodeOutcome::Succeed { output } => {
                if let Some(snap) = c.node_snapshots.get_mut(&node_id) {
                    snap.output = output;
                }
                c.complete_node_success(node_id, 0)?;
                if c.run_status() == &RunStatus::Running {
                    route_or_fail(&mut c, workflow, node_id, &NodeStatus::Succeeded);
                }
            }
            MockNodeOutcome::Fail { reason } => {
                let max_retries = node.retry_policy.max_retries;
                let attempt = c.node_snapshots[&node_id].attempt;
                let remaining = max_retries.saturating_sub(attempt.saturating_sub(1));
                if remaining > 0 {
                    if remaining == 1 {
                        c.emit_guardrail_warning(
                            "max_retries",
                            GuardrailSeverity::High,
                            &format!("Node {} on last retry ({}/{})", node_id, max_retries - 1, max_retries),
                            (max_retries - 1) as f64,
                            max_retries as f64,
                            Some(node_id),
                        );
                    }
                    c.fail_node(node_id, reason, remaining)?;
                } else {
                    c.emit_guardrail_exceeded(
                        "max_retries",
                        &format!("Node {} exhausted all {} retries", node_id, max_retries),
                        max_retries as f64,
                        max_retries as f64,
                        "fail_node",
                        Some(node_id),
                    );
                    c.transition_node(node_id, NodeTransitionInput::Fail { reason: reason.clone(), duration_ms: None })?;
                    if !apply_routing(&mut c, workflow, node_id, &NodeStatus::Failed) {
                        c.transition_run(RunTransitionInput::Fail {
                            reason: format!("node {} failed: {}", node_id, reason),
                            failed_node_id: Some(node_id),
                            duration_ms: None,
                        })?;
                    }
                }
            }
            _ => unreachable!("validated by validate_script"),
        }
    };

    let final_state = TraceProjection {
        run_status: Some(c.run_status().clone()),
        node_status: c.node_snapshots.iter().map(|(id, s)| (*id, s.status.clone())).collect(),
    };
    let trace = SimulationTrace {
        run_id: ctx.simulation_id,
        workflow_id: workflow.workflow_id,
        workflow_revision: workflow.version,
        entries: c.emitted_events().iter().map(TraceEntry::from_event).collect(),
    };
    Ok(WorkflowSimulation { trace, final_state, stop })
}

fn route_or_fail(
    c: &mut RunCoordinator<VecLog>,
    workflow: &WorkflowDefinition,
    node_id: Uuid,
    status: &NodeStatus,
) {
    if !apply_routing(c, workflow, node_id, status) {
        let _ = c.transition_run(RunTransitionInput::Fail {
            reason: format!("router.no_match: no outgoing edge condition matched after node {} succeeded", node_id),
            failed_node_id: Some(node_id),
            duration_ms: None,
        });
    }
}
