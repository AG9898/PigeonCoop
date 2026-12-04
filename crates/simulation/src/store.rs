// Isolated simulation storage and read-only replay (ENGINE-900, DEC-022).
//
// Simulation traces are written through the shared `Recorder` (same validation,
// redaction, sequencing and inspection) but only into a dedicated simulation
// database: `SimulationStore::open` marks the database as a simulation store
// and refuses one that holds real recorded runs or is marked otherwise. Every
// stored report is `mode: simulation`, `source: assistant_report`, without
// evidence, task-cycle worktree or control request.

use chrono::Duration;
use event_model::report::{RecordMode, ReportBody, ReportEnvelope, SourceTier, REPORT_SCHEMA_VERSION};
use persistence::recording::{AppendAck, RecordError, Recorder, RunInspection};
use persistence::repositories::settings::{SettingsRepoError, SettingsRepository};
use persistence::sqlite::Db;
use thiserror::Error;
use uuid::Uuid;

use crate::trace::{SimulationContext, SimulationTrace, TraceEntry};

/// Settings key marking what a database stores.
pub const STORE_KIND_SETTING: &str = "pigeoncoop.store_kind";
pub const SIMULATION_STORE_KIND: &str = "simulation";

const REPLAY_PAGE: u32 = 500;

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("database is not an isolated simulation store: {0}")]
    NotIsolated(String),
    #[error("run {0} is not a stored simulation")]
    NotSimulation(Uuid),
    #[error("simulation trace and context disagree on run id")]
    RunMismatch,
    #[error("stored simulation report {0} is not an activity record")]
    UnexpectedBody(String),
    #[error(transparent)]
    Record(#[from] RecordError),
    #[error(transparent)]
    Settings(#[from] SettingsRepoError),
}

pub struct SimulationStore<'db> {
    recorder: Recorder<'db>,
}

impl<'db> SimulationStore<'db> {
    /// Claim `db` as a simulation store. Refuses databases with real runs or a
    /// different store marker, so simulation never mixes with real history.
    pub fn open(db: &'db Db) -> Result<Self, StoreError> {
        let settings = SettingsRepository::new(db);
        match settings.get_setting(STORE_KIND_SETTING)? {
            Some(v) if v.as_str() == Some(SIMULATION_STORE_KIND) => {}
            Some(v) => return Err(StoreError::NotIsolated(format!("store kind is {v}"))),
            None => {
                let recorder = Recorder::new(db);
                if let Some(real) = recorder.list_runs()?.into_iter().find(|r| r.mode == RecordMode::Real) {
                    return Err(StoreError::NotIsolated(format!("contains real run {}", real.run_id)));
                }
                settings.set_setting(STORE_KIND_SETTING, &serde_json::json!(SIMULATION_STORE_KIND))?;
            }
        }
        Ok(Self { recorder: Recorder::new(db) })
    }

    /// Append a trace as simulation reports. Report ids and timestamps derive
    /// from the context, so re-recording the same simulation is idempotent.
    pub fn record(&self, trace: &SimulationTrace, ctx: &SimulationContext) -> Result<Vec<AppendAck>, StoreError> {
        if trace.run_id != ctx.simulation_id {
            return Err(StoreError::RunMismatch);
        }
        trace
            .entries
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let report = ReportEnvelope {
                    schema_version: REPORT_SCHEMA_VERSION,
                    report_id: format!("sim:{}:{:06}", trace.run_id, i + 1),
                    source: SourceTier::AssistantReport,
                    mode: RecordMode::Simulation,
                    owner: ctx.owner.clone(),
                    run_id: trace.run_id,
                    workflow_id: trace.workflow_id,
                    workflow_revision: trace.workflow_revision,
                    task_cycle: None,
                    produced_at: ctx.clock_origin + Duration::milliseconds(i as i64),
                    causation_id: None,
                    correlation_id: None,
                    body: ReportBody::Activity {
                        event_type: e.event_type.clone(),
                        node_id: e.node_id,
                        payload: e.payload.clone(),
                    },
                    evidence: vec![],
                    redactions: vec![],
                    coverage: vec![],
                };
                Ok(self.recorder.append_report(&report)?)
            })
            .collect()
    }

    /// Read-only replay: rebuild the trace from stored reports in sequence order.
    pub fn replay(&self, run_id: Uuid) -> Result<SimulationTrace, StoreError> {
        let ctx = self.recorder.run_context(run_id)?.ok_or(StoreError::NotSimulation(run_id))?;
        if ctx.mode != RecordMode::Simulation {
            return Err(StoreError::NotSimulation(run_id));
        }
        let mut entries = Vec::new();
        let mut after = 0;
        loop {
            let page = self.recorder.reports_after(run_id, after, REPLAY_PAGE)?;
            let Some((last, _, _)) = page.last() else { break };
            after = *last;
            for (_, report, _) in page {
                if report.mode != RecordMode::Simulation {
                    return Err(StoreError::NotSimulation(run_id));
                }
                match report.body {
                    ReportBody::Activity { event_type, node_id, payload } => {
                        entries.push(TraceEntry { event_type, node_id, payload })
                    }
                    _ => return Err(StoreError::UnexpectedBody(report.report_id)),
                }
            }
        }
        Ok(SimulationTrace { run_id, workflow_id: ctx.workflow_id, workflow_revision: ctx.workflow_revision, entries })
    }

    /// Shared inspection over the stored simulation (coverage, pending requests).
    pub fn inspect(&self, run_id: Uuid) -> Result<RunInspection, StoreError> {
        Ok(self.recorder.inspect_run(run_id)?)
    }
}
