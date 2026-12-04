// Simulator isolation (ENGINE-900, TESTING.md): no executor path, no network
// access, no selected-repository change, and no mixing with real history.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::net::TcpListener;
use std::path::{Path, PathBuf};

use chrono::Utc;
use common::*;
use event_model::report::{RecordMode, ReportBody, ReportEnvelope, SourceTier, REPORT_SCHEMA_VERSION};
use persistence::recording::Recorder;
use persistence::sqlite::Db;
use simulation::*;
use uuid::Uuid;
use workflow_model::node::RetryPolicy;

/// Any dependency that could reach a real agent, shell, PTY or network.
const FORBIDDEN_CRATES: &[&str] =
    &["runtime-adapters", "runtime_adapters", "tokio", "reqwest", "hyper", "portable-pty", "duct", "subprocess"];
/// Source patterns that would open an executor, network or filesystem path.
const FORBIDDEN_SOURCE: &[&str] =
    &["std::process", "Command::new", "std::net", "TcpStream", "UdpSocket", "std::fs", "runtime_adapters", "tokio"];

fn dependency_section(manifest: &str) -> &str {
    let start = manifest.find("[dependencies]").expect("dependencies section");
    let rest = &manifest[start..];
    let end = rest[1..].find("\n[").map(|i| i + 1).unwrap_or(rest.len());
    &rest[..end]
}

#[test]
fn simulator_dependency_graph_has_no_executor_crate() {
    for (name, manifest) in [
        ("simulation", include_str!("../Cargo.toml")),
        ("core-engine", include_str!("../../core-engine/Cargo.toml")),
        ("persistence", include_str!("../../persistence/Cargo.toml")),
        ("event-model", include_str!("../../event-model/Cargo.toml")),
        ("workflow-model", include_str!("../../workflow-model/Cargo.toml")),
    ] {
        let deps = dependency_section(manifest);
        for bad in FORBIDDEN_CRATES {
            // core-engine keeps a tokio dependency for the legacy async driver; it
            // has no process/network use (checked below), so only executor crates
            // are forbidden there.
            if *bad == "tokio" && name != "simulation" {
                continue;
            }
            assert!(!deps.contains(bad), "{name} must not depend on {bad}");
        }
    }
}

#[test]
fn simulator_source_has_no_executor_network_or_fs_path() {
    for (file, src) in [
        ("lib.rs", include_str!("../src/lib.rs")),
        ("workflow.rs", include_str!("../src/workflow.rs")),
        ("task_loop.rs", include_str!("../src/task_loop.rs")),
        ("trace.rs", include_str!("../src/trace.rs")),
        ("store.rs", include_str!("../src/store.rs")),
    ] {
        for bad in FORBIDDEN_SOURCE {
            assert!(!src.contains(bad), "simulation/src/{file} must not use {bad}");
        }
    }
    // The shared engine pieces the driver calls are process/network free too.
    for (file, src) in [
        ("execution", include_str!("../../core-engine/src/execution/mod.rs")),
        ("coordinator", include_str!("../../core-engine/src/coordinator.rs")),
        ("review", include_str!("../../core-engine/src/review/mod.rs")),
        ("scheduler", include_str!("../../core-engine/src/scheduler/mod.rs")),
    ] {
        for bad in ["std::process", "Command::new", "std::net", "TcpStream"] {
            assert!(!src.contains(bad), "core-engine {file} must not use {bad}");
        }
    }
}

fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(snapshot(&path));
        } else {
            out.insert(path.clone(), fs::read(&path).unwrap());
        }
    }
    out
}

#[test]
fn simulation_never_executes_commands_or_touches_the_selected_repository() {
    // A selected repository whose workflow commands would write marker files
    // and call a loopback probe if any real agent/shell executor ran.
    let repo = std::env::temp_dir().join(format!("pigeoncoop-sim-repo-{}", Uuid::new_v4()));
    fs::create_dir_all(repo.join("src")).unwrap();
    fs::write(repo.join("README.md"), "selected repository\n").unwrap();
    fs::write(repo.join("src/main.rs"), "fn main() {}\n").unwrap();
    let before = snapshot(&repo);

    let probe = TcpListener::bind("127.0.0.1:0").unwrap();
    probe.set_nonblocking(true).unwrap();
    let probe_addr = probe.local_addr().unwrap().to_string();
    let repo_str = repo.to_string_lossy().to_string();

    let mut wf = plan_execute_review(&repo_str, &probe_addr);
    wf.nodes[2].retry_policy = RetryPolicy { max_retries: 1, max_runtime_ms: None };
    let script = MockScript {
        outcomes: [
            (id(3), vec![MockNodeOutcome::Fail { reason: "mock".into() }, MockNodeOutcome::Succeed { output: None }]),
            (id(4), vec![MockNodeOutcome::Approve { comment: None }]),
        ]
        .into_iter()
        .collect(),
    };
    let c = ctx(20);
    let sim = simulate_workflow(&wf, &script, &c).unwrap();
    let db = Db::open_in_memory().unwrap();
    let store = SimulationStore::open(&db).unwrap();
    store.record(&sim.trace, &c).unwrap();
    store.replay(c.simulation_id).unwrap();

    assert_eq!(snapshot(&repo), before, "selected repository must be unchanged");
    assert!(!repo.join("AGENT_RAN").exists() && !repo.join("TOOL_RAN").exists());
    match probe.accept() {
        Err(e) if e.kind() == ErrorKind::WouldBlock => {}
        other => panic!("a node command reached the network probe: {other:?}"),
    }
    let text = serde_json::to_string(&sim.trace).unwrap();
    assert!(!text.contains(&repo_str), "simulation records never reference the repository");
    fs::remove_dir_all(&repo).unwrap();
}

fn real_report(run_id: Uuid) -> ReportEnvelope {
    let c = ctx(0);
    ReportEnvelope {
        schema_version: REPORT_SCHEMA_VERSION,
        report_id: format!("real-{run_id}"),
        source: SourceTier::AssistantReport,
        mode: RecordMode::Real,
        owner: c.owner,
        run_id,
        workflow_id: id(0xF0),
        workflow_revision: 3,
        task_cycle: None,
        produced_at: Utc::now(),
        causation_id: None,
        correlation_id: None,
        body: ReportBody::Activity { event_type: "run.started".into(), node_id: None, payload: serde_json::json!({}) },
        evidence: vec![],
        redactions: vec![],
        coverage: vec![],
    }
}

#[test]
fn simulation_store_refuses_real_history_and_real_runs_are_not_replayable() {
    // A project database with real history cannot become a simulation store.
    let project = Db::open_in_memory().unwrap();
    let real_run = Uuid::new_v4();
    Recorder::new(&project).append_report(&real_report(real_run)).unwrap();
    assert!(matches!(SimulationStore::open(&project), Err(StoreError::NotIsolated(_))));

    // Simulating leaves a separate project database untouched.
    let untouched = Db::open_in_memory().unwrap();
    let c = ctx(21);
    let sim = simulate_workflow(&plan_execute_review("/r", "127.0.0.1:9"), &MockScript::default(), &c).unwrap();
    let sim_db = Db::open_in_memory().unwrap();
    let store = SimulationStore::open(&sim_db).unwrap();
    store.record(&sim.trace, &c).unwrap();
    assert!(Recorder::new(&untouched).list_runs().unwrap().is_empty());

    // A simulation run cannot be continued as a real run (owner/mode pinned).
    let mut conversion = real_report(c.simulation_id);
    conversion.owner = c.owner.clone();
    conversion.workflow_revision = sim.trace.workflow_revision;
    assert!(Recorder::new(&sim_db).append_report(&conversion).is_err());

    // Re-opening is fine; unknown runs are not replayable simulations.
    let store = SimulationStore::open(&sim_db).unwrap();
    assert!(matches!(store.replay(Uuid::new_v4()), Err(StoreError::NotSimulation(_))));
}
