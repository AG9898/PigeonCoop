// Mock bounded task loop (ENGINE-900): the project-plan -> edit-workboard ->
// ralphloop(start-task) template's cycle bounds and stop conditions, simulated
// with explicit per-task outcomes. No worker, worktree, board write or check is
// involved, so the trace uses `simulation.*` activity types and carries no
// `task_cycle` worktree reference (that would imply a real branch/commit).

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::trace::{SimulationContext, SimulationTrace, TraceEntry};
use crate::workflow::SimulationError;

/// Explicit mock result of one worker cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MockCycleOutcome {
    #[default]
    Done,
    Failed,
    Blocked,
    NoProgress,
    MalformedSummary,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MockTask {
    pub id: String,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub outcome: MockCycleOutcome,
}

/// Explicit loop bound. At least one limit must be set and non-zero; the
/// ralphloop contract never dispatches without a bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoopBound {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tasks: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_iterations: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskLoopSpec {
    pub workflow_id: Uuid,
    pub workflow_revision: u32,
    pub bound: LoopBound,
    /// Board order; the first startable task is chosen each cycle.
    pub tasks: Vec<MockTask>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "stop", rename_all = "snake_case")]
pub enum LoopStop {
    TaskBoundReached { tasks_done: u32 },
    IterationBoundReached { iterations: u32 },
    NoStartableTask,
    WorkerFailed { task_id: String },
    WorkerBlocked { task_id: String },
    NoProgress { task_id: String },
    MalformedSummary { task_id: String },
}

/// Simulate a bounded task loop. Returns the trace and the stop condition.
pub fn simulate_task_loop(
    spec: &TaskLoopSpec,
    ctx: &SimulationContext,
) -> Result<(SimulationTrace, LoopStop), SimulationError> {
    let bound = spec.bound;
    if bound.max_tasks.unwrap_or(0) == 0 && bound.max_iterations.unwrap_or(0) == 0 {
        return Err(SimulationError::InvalidScript("task loop needs a non-zero max_tasks or max_iterations".into()));
    }
    if matches!(bound.max_tasks, Some(0)) || matches!(bound.max_iterations, Some(0)) {
        return Err(SimulationError::InvalidScript("loop bounds must be non-zero when set".into()));
    }
    let ids: HashSet<&str> = spec.tasks.iter().map(|t| t.id.as_str()).collect();
    if ids.len() != spec.tasks.len() {
        return Err(SimulationError::InvalidScript("duplicate task id".into()));
    }
    if let Some(dep) = spec.tasks.iter().flat_map(|t| &t.depends_on).find(|d| !ids.contains(d.as_str())) {
        return Err(SimulationError::InvalidScript(format!("unknown dependency {dep}")));
    }

    let mut entries = vec![TraceEntry {
        event_type: "simulation.loop.started".into(),
        node_id: None,
        payload: json!({ "max_tasks": bound.max_tasks, "max_iterations": bound.max_iterations }),
    }];
    let mut done: HashSet<&str> = HashSet::new();
    let mut iterations = 0u32;

    let stop = loop {
        if bound.max_iterations.is_some_and(|m| iterations >= m) {
            break LoopStop::IterationBoundReached { iterations };
        }
        let Some(task) = spec
            .tasks
            .iter()
            .find(|t| !done.contains(t.id.as_str()) && t.depends_on.iter().all(|d| done.contains(d.as_str())))
        else {
            break LoopStop::NoStartableTask;
        };
        iterations += 1;
        entries.push(TraceEntry {
            event_type: "simulation.task_cycle.started".into(),
            node_id: None,
            payload: json!({ "iteration": iterations, "task_id": task.id }),
        });
        entries.push(TraceEntry {
            event_type: "simulation.task_cycle.finished".into(),
            node_id: None,
            payload: json!({ "iteration": iterations, "task_id": task.id, "outcome": task.outcome }),
        });
        let id = task.id.clone();
        match task.outcome {
            MockCycleOutcome::Done => {
                done.insert(task.id.as_str());
                let tasks_done = done.len() as u32;
                if bound.max_tasks.is_some_and(|m| tasks_done >= m) {
                    break LoopStop::TaskBoundReached { tasks_done };
                }
            }
            MockCycleOutcome::Failed => break LoopStop::WorkerFailed { task_id: id },
            MockCycleOutcome::Blocked => break LoopStop::WorkerBlocked { task_id: id },
            MockCycleOutcome::NoProgress => break LoopStop::NoProgress { task_id: id },
            MockCycleOutcome::MalformedSummary => break LoopStop::MalformedSummary { task_id: id },
        }
    };

    entries.push(TraceEntry {
        event_type: "simulation.loop.stopped".into(),
        node_id: None,
        payload: json!({ "iterations": iterations, "tasks_done": done.len(), "stop": stop }),
    });
    let trace = SimulationTrace {
        run_id: ctx.simulation_id,
        workflow_id: spec.workflow_id,
        workflow_revision: spec.workflow_revision,
        entries,
    };
    Ok((trace, stop))
}
