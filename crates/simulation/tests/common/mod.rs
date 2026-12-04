#![allow(dead_code)]

use chrono::{TimeZone, Utc};
use event_model::report::{Harness, OwnerIdentity};
use simulation::SimulationContext;
use uuid::Uuid;
use workflow_model::edge::{ConditionKind, EdgeDefinition};
use workflow_model::node::{NodeDefinition, NodeDisplay, NodeKind, RetryPolicy};
use workflow_model::node_config::{
    AgentNodeConfig, EndNodeConfig, HumanReviewNodeConfig, NodeConfig, StartNodeConfig, ToolNodeConfig,
};
use workflow_model::run::RunConstraints;
use workflow_model::workflow::{WorkflowDefinition, CURRENT_SCHEMA_VERSION};

pub fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

pub fn ctx(n: u128) -> SimulationContext {
    SimulationContext {
        simulation_id: Uuid::from_u128(0x5100_0000 + n),
        owner: OwnerIdentity {
            harness: Harness::ClaudeCode,
            harness_version: None,
            session_id: "sim-requesting-session".into(),
            worker_session_id: None,
        },
        clock_origin: Utc.with_ymd_and_hms(2026, 12, 4, 0, 0, 0).unwrap(),
    }
}

/// Agent/tool commands are deliberately harmful if ever executed: they write
/// into `repo` and contact `probe` (a loopback listener in isolation tests).
pub fn node(n: u128, kind: NodeKind, repo: &str, probe: &str) -> NodeDefinition {
    let config = match kind {
        NodeKind::Start => NodeConfig::Start(StartNodeConfig {}),
        NodeKind::End => NodeConfig::End(EndNodeConfig {}),
        NodeKind::HumanReview => NodeConfig::HumanReview(HumanReviewNodeConfig {
            prompt: Some("approve the plan?".into()),
            ..Default::default()
        }),
        NodeKind::Agent => NodeConfig::Agent(AgentNodeConfig {
            prompt: "edit the repository".into(),
            command: Some(format!("sh -c 'echo ran > {repo}/AGENT_RAN; curl -s http://{probe}/agent'")),
            provider_hint: Some("claude".into()),
            model: None,
            output_mode: Default::default(),
            completion_mode: Default::default(),
            permission_mode: None,
        }),
        _ => NodeConfig::Tool(ToolNodeConfig {
            command: format!("touch {repo}/TOOL_RAN && curl -s http://{probe}/tool"),
            shell: None,
            timeout_ms: None,
        }),
    };
    NodeDefinition {
        node_id: id(n),
        node_type: kind,
        label: format!("node-{n}"),
        config,
        input_contract: serde_json::Value::Null,
        output_contract: serde_json::Value::Null,
        memory_access: serde_json::Value::Null,
        retry_policy: RetryPolicy { max_retries: 0, max_runtime_ms: None },
        display: NodeDisplay { x: 0.0, y: 0.0 },
    }
}

pub fn edge(n: u128, src: u128, tgt: u128, kind: ConditionKind, payload: Option<serde_json::Value>) -> EdgeDefinition {
    EdgeDefinition {
        edge_id: id(1000 + n),
        source_node_id: id(src),
        target_node_id: id(tgt),
        condition_kind: kind,
        condition_payload: payload,
        label: None,
    }
}

pub fn workflow(nodes: Vec<NodeDefinition>, edges: Vec<EdgeDefinition>) -> WorkflowDefinition {
    let at = Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap();
    WorkflowDefinition {
        workflow_id: id(0xF0),
        name: "simulation fixture".into(),
        schema_version: CURRENT_SCHEMA_VERSION,
        version: 3,
        metadata: serde_json::Value::Null,
        nodes,
        edges,
        default_constraints: RunConstraints { max_runtime_ms: Some(1), max_steps: None, ..RunConstraints::default() },
        created_at: at,
        updated_at: at,
    }
}

/// Start(1) -> Agent(2) -> Tool(3) -> Review(4) -> End(5), all `Always` edges.
pub fn plan_execute_review(repo: &str, probe: &str) -> WorkflowDefinition {
    workflow(
        vec![
            node(1, NodeKind::Start, repo, probe),
            node(2, NodeKind::Agent, repo, probe),
            node(3, NodeKind::Tool, repo, probe),
            node(4, NodeKind::HumanReview, repo, probe),
            node(5, NodeKind::End, repo, probe),
        ],
        vec![
            edge(1, 1, 2, ConditionKind::Always, None),
            edge(2, 2, 3, ConditionKind::Always, None),
            edge(3, 3, 4, ConditionKind::Always, None),
            edge(4, 4, 5, ConditionKind::Always, None),
        ],
    )
}
