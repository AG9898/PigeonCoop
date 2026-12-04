// Deterministic mock fixtures: success, failure, review, retry, routing and
// limits replay identically from isolated simulation storage (ENGINE-900).

mod common;

use common::*;
use event_model::report::{RecordMode, ReportEnvelope, SourceTier};
use persistence::recording::{AppendAck, Recorder};
use persistence::sqlite::Db;
use serde_json::json;
use simulation::*;
use uuid::Uuid;
use workflow_model::edge::ConditionKind;
use workflow_model::node::{NodeKind, RetryPolicy};
use workflow_model::run::{NodeStatus, RunStatus};
use workflow_model::workflow::WorkflowDefinition;

const REPO: &str = "/nonexistent/selected-repo";
const PROBE: &str = "127.0.0.1:9";

fn script(entries: Vec<(u128, Vec<MockNodeOutcome>)>) -> MockScript {
    MockScript { outcomes: entries.into_iter().map(|(n, o)| (id(n), o)).collect() }
}

fn types(sim: &WorkflowSimulation) -> Vec<&str> {
    sim.trace.entries.iter().map(|e| e.event_type.as_str()).collect()
}

/// Run a fixture twice, record it, replay it, and check every view agrees.
fn run_fixture(wf: &WorkflowDefinition, script: &MockScript, n: u128) -> WorkflowSimulation {
    let c = ctx(n);
    let first = simulate_workflow(wf, script, &c).expect("simulate");
    let second = simulate_workflow(wf, script, &c).expect("simulate again");
    assert_eq!(first, second, "same fixture must produce an identical simulation");

    let node_ids = wf.nodes.iter().map(|n| n.node_id);
    assert_eq!(first.trace.project(node_ids.clone()), first.final_state, "trace must project to engine state");

    let db = Db::open_in_memory().unwrap();
    let store = SimulationStore::open(&db).unwrap();
    let acks = store.record(&first.trace, &c).unwrap();
    assert!(acks.iter().all(|a| matches!(a, AppendAck::Appended { .. })));
    let replayed = store.replay(c.simulation_id).unwrap();
    assert_eq!(replayed, first.trace, "replay must reproduce the trace");
    assert_eq!(replayed.project(node_ids), first.final_state, "replay must reproduce final state");

    // Re-recording the same deterministic simulation is an idempotent retry.
    let again = store.record(&second.trace, &c).unwrap();
    assert!(again.iter().all(|a| matches!(a, AppendAck::Duplicate { .. })));

    assert_marked_simulation(&db, c.simulation_id);
    first
}

fn assert_marked_simulation(db: &Db, run_id: Uuid) {
    let recorder = Recorder::new(db);
    let reports: Vec<ReportEnvelope> =
        recorder.reports_after(run_id, 0, 10_000).unwrap().into_iter().map(|(_, r, _)| r).collect();
    assert!(!reports.is_empty());
    for r in &reports {
        assert_eq!(r.mode, RecordMode::Simulation);
        assert_eq!(r.source, SourceTier::AssistantReport);
        assert!(r.evidence.is_empty() && r.task_cycle.is_none());
    }
    let inspection = recorder.inspect_run(run_id).unwrap();
    assert!(inspection.pending_requests.is_empty(), "mock review never creates a control request");
    assert!(recorder.list_runs().unwrap().iter().all(|r| r.mode == RecordMode::Simulation));
}

#[test]
fn success_fixture() {
    let wf = plan_execute_review(REPO, PROBE);
    let sim = run_fixture(&wf, &script(vec![(4, vec![MockNodeOutcome::Approve { comment: None }])]), 1);
    assert_eq!(sim.stop, SimulationStop::Completed);
    assert_eq!(sim.final_state.run_status, Some(RunStatus::Succeeded));
    assert!(sim.final_state.node_status.values().all(|s| *s == NodeStatus::Succeeded));
    // max_runtime_ms = 1 in the fixture: wall-clock limits are not simulated.
    assert!(!types(&sim).contains(&"guardrail.exceeded"));
    // No node event points at a real workspace.
    for e in sim.trace.entries.iter().filter(|e| e.event_type == "node.started") {
        assert_eq!(e.payload["workspace_root"], SIMULATION_WORKSPACE);
    }
}

#[test]
fn failure_fixture() {
    // `Always` edges are followed after failure too, so gate the review on success.
    let mut wf = plan_execute_review(REPO, PROBE);
    wf.edges[2].condition_kind = ConditionKind::OnSuccess;
    let s = script(vec![(3, vec![MockNodeOutcome::Fail { reason: "mock test failure".into() }])]);
    let sim = run_fixture(&wf, &s, 2);
    assert_eq!(sim.final_state.run_status, Some(RunStatus::Failed));
    assert_eq!(sim.final_state.node_status[&id(3)], NodeStatus::Failed);
    assert_eq!(sim.final_state.node_status[&id(4)], NodeStatus::Ready);
    let t = types(&sim);
    assert!(t.contains(&"guardrail.exceeded") && t.contains(&"router.no_match"));
}

#[test]
fn review_reject_and_unscripted_review_fixtures() {
    let wf = plan_execute_review(REPO, PROBE);
    let s = script(vec![(4, vec![MockNodeOutcome::Reject { reason: "mock reject".into() }])]);
    let sim = run_fixture(&wf, &s, 3);
    assert_eq!(sim.final_state.run_status, Some(RunStatus::Failed));
    assert!(types(&sim).contains(&"review.rejected"));

    // No scripted decision: the gate is never auto-approved.
    let sim = run_fixture(&wf, &MockScript::default(), 4);
    assert_eq!(sim.stop, SimulationStop::AwaitingMockReview { node_id: id(4) });
    assert_eq!(sim.final_state.run_status, Some(RunStatus::Paused));
    assert_eq!(sim.final_state.node_status[&id(4)], NodeStatus::Waiting);
    assert!(!types(&sim).contains(&"review.approved"));
}

#[test]
fn retry_fixture() {
    let mut wf = plan_execute_review(REPO, PROBE);
    wf.nodes[2].retry_policy = RetryPolicy { max_retries: 2, max_runtime_ms: None };
    let s = script(vec![
        (3, vec![
            MockNodeOutcome::Fail { reason: "flaky 1".into() },
            MockNodeOutcome::Fail { reason: "flaky 2".into() },
            MockNodeOutcome::Succeed { output: None },
        ]),
        (4, vec![MockNodeOutcome::Approve { comment: Some("mock".into()) }]),
    ]);
    let sim = run_fixture(&wf, &s, 5);
    assert_eq!(sim.final_state.run_status, Some(RunStatus::Succeeded));
    let t = types(&sim);
    assert_eq!(t.iter().filter(|e| **e == "node.retry_scheduled").count(), 2);
    assert!(t.contains(&"guardrail.warning"));
}

#[test]
fn review_retry_fixture_requeues_failed_target() {
    // Start -> Tool --on_failure--> Review -> End; Tool --on_success--> End.
    let wf = workflow(
        vec![
            node(1, NodeKind::Start, REPO, PROBE),
            node(3, NodeKind::Tool, REPO, PROBE),
            node(4, NodeKind::HumanReview, REPO, PROBE),
            node(5, NodeKind::End, REPO, PROBE),
        ],
        vec![
            edge(1, 1, 3, ConditionKind::Always, None),
            edge(2, 3, 4, ConditionKind::OnFailure, None),
            edge(3, 4, 5, ConditionKind::Always, None),
        ],
    );
    let s = script(vec![
        (3, vec![MockNodeOutcome::Fail { reason: "first".into() }, MockNodeOutcome::Succeed { output: None }]),
        (4, vec![MockNodeOutcome::Retry { target_node_id: id(3), comment: None }]),
    ]);
    let sim = run_fixture(&wf, &s, 6);
    assert!(types(&sim).contains(&"review.retry_requested"));
    assert_eq!(sim.final_state.node_status[&id(3)], NodeStatus::Succeeded);
    assert_eq!(sim.stop, SimulationStop::Completed);
}

#[test]
fn routing_fixture_follows_mock_output() {
    // Start -> Tool; Tool --verdict=pass--> A(Tool 6); Tool --verdict=fail--> B(Tool 7); both -> End.
    let wf = workflow(
        vec![
            node(1, NodeKind::Start, REPO, PROBE),
            node(3, NodeKind::Tool, REPO, PROBE),
            node(6, NodeKind::Tool, REPO, PROBE),
            node(7, NodeKind::Tool, REPO, PROBE),
            node(5, NodeKind::End, REPO, PROBE),
        ],
        vec![
            edge(1, 1, 3, ConditionKind::Always, None),
            edge(2, 3, 6, ConditionKind::Expression, Some(json!({"key": "verdict", "equals": "pass"}))),
            edge(3, 3, 7, ConditionKind::Expression, Some(json!({"key": "verdict", "equals": "fail"}))),
            edge(4, 6, 5, ConditionKind::Always, None),
            edge(5, 7, 5, ConditionKind::Always, None),
        ],
    );
    let s = script(vec![(3, vec![MockNodeOutcome::Succeed { output: Some(json!({"verdict": "pass"})) }])]);
    let sim = run_fixture(&wf, &s, 7);
    assert_eq!(sim.final_state.node_status[&id(6)], NodeStatus::Succeeded);
    assert_eq!(sim.final_state.node_status[&id(7)], NodeStatus::Skipped);
    assert!(types(&sim).contains(&"router.branch_selected"));
}

#[test]
fn step_limit_fixture() {
    let mut wf = plan_execute_review(REPO, PROBE);
    wf.default_constraints.max_steps = Some(2);
    let sim = run_fixture(&wf, &MockScript::default(), 8);
    assert_eq!(sim.final_state.run_status, Some(RunStatus::Failed));
    assert!(sim.trace.entries.iter().any(|e| e.event_type == "guardrail.exceeded" && e.payload["guardrail"] == "max_steps"));
}

#[test]
fn invalid_scripts_and_workflows_are_rejected() {
    let wf = plan_execute_review(REPO, PROBE);
    let c = ctx(9);
    let bad = script(vec![(3, vec![MockNodeOutcome::Approve { comment: None }])]);
    assert!(matches!(simulate_workflow(&wf, &bad, &c), Err(SimulationError::InvalidScript(_))));
    let bad = script(vec![(4, vec![MockNodeOutcome::Succeed { output: None }])]);
    assert!(matches!(simulate_workflow(&wf, &bad, &c), Err(SimulationError::InvalidScript(_))));
    let bad = script(vec![(99, vec![MockNodeOutcome::Succeed { output: None }])]);
    assert!(matches!(simulate_workflow(&wf, &bad, &c), Err(SimulationError::InvalidScript(_))));
    let mut no_end = wf.clone();
    no_end.nodes.pop();
    no_end.edges.pop();
    assert!(matches!(simulate_workflow(&no_end, &MockScript::default(), &c), Err(SimulationError::InvalidWorkflow(_))));
}

#[test]
fn mock_script_is_json_serializable() {
    let s = script(vec![(4, vec![MockNodeOutcome::Retry { target_node_id: id(3), comment: None }])]);
    let text = serde_json::to_string(&s).unwrap();
    assert!(text.contains("\"outcome\":\"retry\""));
    assert_eq!(serde_json::from_str::<MockScript>(&text).unwrap(), s);
}

fn loop_spec(bound: LoopBound, tasks: Vec<(&str, &[&str], MockCycleOutcome)>) -> TaskLoopSpec {
    TaskLoopSpec {
        workflow_id: id(0xF1),
        workflow_revision: 1,
        bound,
        tasks: tasks
            .into_iter()
            .map(|(t, deps, outcome)| MockTask {
                id: t.into(),
                depends_on: deps.iter().map(|d| d.to_string()).collect(),
                outcome,
            })
            .collect(),
    }
}

#[test]
fn task_loop_bounds_and_stop_conditions() {
    use MockCycleOutcome::*;
    let tasks = || vec![("B", &["A"][..], Done), ("A", &[][..], Done), ("C", &["B"][..], Done)];
    let c = ctx(10);

    let (trace, stop) =
        simulate_task_loop(&loop_spec(LoopBound { max_tasks: Some(2), max_iterations: None }, tasks()), &c).unwrap();
    assert_eq!(stop, LoopStop::TaskBoundReached { tasks_done: 2 });
    let order: Vec<_> = trace
        .entries
        .iter()
        .filter(|e| e.event_type == "simulation.task_cycle.started")
        .map(|e| e.payload["task_id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(order, ["A", "B"], "dependency order, one task per cycle");

    let (_, stop) =
        simulate_task_loop(&loop_spec(LoopBound { max_tasks: None, max_iterations: Some(1) }, tasks()), &c).unwrap();
    assert_eq!(stop, LoopStop::IterationBoundReached { iterations: 1 });

    let (_, stop) =
        simulate_task_loop(&loop_spec(LoopBound { max_tasks: Some(5), max_iterations: None }, tasks()), &c).unwrap();
    assert_eq!(stop, LoopStop::NoStartableTask);

    for (outcome, expected) in [
        (Failed, LoopStop::WorkerFailed { task_id: "A".into() }),
        (Blocked, LoopStop::WorkerBlocked { task_id: "A".into() }),
        (NoProgress, LoopStop::NoProgress { task_id: "A".into() }),
        (MalformedSummary, LoopStop::MalformedSummary { task_id: "A".into() }),
    ] {
        let spec = loop_spec(LoopBound { max_tasks: Some(3), max_iterations: None }, vec![("A", &[][..], outcome), ("B", &[][..], Done)]);
        assert_eq!(simulate_task_loop(&spec, &c).unwrap().1, expected);
    }

    for bound in [LoopBound::default(), LoopBound { max_tasks: Some(0), max_iterations: Some(3) }] {
        assert!(simulate_task_loop(&loop_spec(bound, tasks()), &c).is_err(), "explicit non-zero bound required");
    }
}

#[test]
fn task_loop_replays_identically() {
    let spec = loop_spec(
        LoopBound { max_tasks: Some(3), max_iterations: Some(3) },
        vec![("A", &[][..], MockCycleOutcome::Done), ("B", &["A"][..], MockCycleOutcome::NoProgress)],
    );
    let c = ctx(11);
    let (trace, stop) = simulate_task_loop(&spec, &c).unwrap();
    assert_eq!(simulate_task_loop(&spec, &c).unwrap(), (trace.clone(), stop));
    let db = Db::open_in_memory().unwrap();
    let store = SimulationStore::open(&db).unwrap();
    store.record(&trace, &c).unwrap();
    assert_eq!(store.replay(c.simulation_id).unwrap(), trace);
    assert_marked_simulation(&db, c.simulation_id);
}
