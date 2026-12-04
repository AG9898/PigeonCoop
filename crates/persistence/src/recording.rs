// Shared recording and inspection service (FOUND-900, DEC-017, DEC-018, DEC-019).
//
// Transport-independent: CLI, MCP, hook and viewer processes call this module
// directly with their own `Db` handle. It has no Tauri, display or executor
// dependency and no operation that dispatches, retries or supervises work:
// reopening a database only reads what is stored.
//
// Write coordination: each process opens the project database in WAL mode with
// a busy timeout (`Db::open`). `append_report` validates first, then runs one
// IMMEDIATE transaction that classifies the report identity and allocates the
// next per-run sequence, so concurrent writers serialize on SQLite's write lock
// and never observe or create gaps.
//
// Read side: `run_records` merges legacy desktop events (`events`, provenance
// `legacy`) and versioned reports (`reports`, provenance = source tier) into one
// ordered view; `inspect_run` derives coverage, lost-contact and pending control
// request state from the stored records on every read. Projections are never
// persisted, so a rejected append cannot leave a partial projection behind.
//
// Redaction (FOUND-903, DEC-020): `append_report` sanitizes every report with the
// project `CapturePolicy` (redaction.rs) before validation and identity checks,
// so unredacted content never reaches the database. `export_run` re-applies the
// same pass (including to legacy events). `prune` deletes report/request rows of
// runs past the retention cutoff and records the prune itself.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use rusqlite::{params, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use event_model::event::RunEvent;
use event_model::report::{
    CaptureCapability, ControlPhase, ControlRequest, CoverageRecord, DuplicateCheck, OwnerIdentity,
    Provenance, RecordMode, ReportBody, ReportEnvelope, ReportValidationError,
};

use crate::redaction::{
    sensitive_process_env, CapturePolicy, PolicyError, Redactor, CAPTURE_POLICY_SETTING,
};
use crate::repositories::events::{EventRepoError, EventRepository};
use crate::repositories::settings::{SettingsRepoError, SettingsRepository};
use event_model::report::RedactionGap;
use crate::sqlite::Db;

#[derive(Debug, Error)]
pub enum RecordError {
    #[error("invalid report: {0}")]
    Invalid(#[from] ReportValidationError),

    /// The identity is already stored with different content (DEC-018).
    #[error("report_id `{0}` already recorded with different content")]
    Conflict(String),

    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("legacy event log error: {0}")]
    Legacy(#[from] EventRepoError),

    #[error("capture policy error: {0}")]
    Policy(#[from] PolicyError),

    #[error("settings error: {0}")]
    Settings(#[from] SettingsRepoError),

    /// The report disagrees with the owner, workflow revision or mode pinned by
    /// the run's first report (FOUND-901, DEC-021): a run has one owner.
    #[error("run {run_id} is pinned to a different {field}")]
    RunContextConflict { run_id: Uuid, field: &'static str },

    /// Prune requested while the project keeps records indefinitely.
    #[error("no retention policy is configured for this project")]
    NoRetentionPolicy,
}

/// Acknowledgment of a durable append. Both variants mean the report is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum AppendAck {
    /// New report stored at this per-run sequence.
    Appended { sequence: u64 },
    /// Identical retry of an already stored report; nothing was appended.
    Duplicate { sequence: u64 },
}

impl AppendAck {
    pub fn sequence(self) -> u64 {
        match self {
            AppendAck::Appended { sequence } | AppendAck::Duplicate { sequence } => sequence,
        }
    }
}

/// Acknowledgment of a control request creation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestAck {
    Created,
    Duplicate,
}

/// Position of a record in the merged per-run view. Legacy desktop events and
/// versioned reports have independent sequences; the merged order is every
/// legacy event first, then every report. (No v1 producer writes both stores
/// for the same run, so no cross-store interleaving is invented.)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "store", content = "sequence", rename_all = "snake_case")]
pub enum RecordPosition {
    Legacy(u64),
    Report(u64),
}

/// Durable cursor for backfill-then-follow: pass the last position seen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordCursor {
    pub legacy: u64,
    pub report: u64,
}

impl RecordCursor {
    pub fn advance(&mut self, position: RecordPosition) {
        match position {
            RecordPosition::Legacy(s) => self.legacy = self.legacy.max(s),
            RecordPosition::Report(s) => self.report = self.report.max(s),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "store", rename_all = "snake_case")]
pub enum RecordItem {
    Legacy { event: RunEvent },
    Report { report: ReportEnvelope, received_at: DateTime<Utc> },
}

/// One entry of the merged legacy + report view.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunRecord {
    pub position: RecordPosition,
    pub provenance: Provenance,
    pub item: RecordItem,
}

/// Pending control request with the latest reported phase, if any.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PendingRequest {
    pub request: ControlRequest,
    /// `None` = requested but not yet delivered.
    pub last_phase: Option<ControlPhase>,
}

/// Derived inspection state for one run. Coverage and contact are reported
/// separately from execution status: lost contact never implies an outcome.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunInspection {
    pub run_id: Uuid,
    pub legacy_event_count: u64,
    pub report_count: u64,
    /// Highest report sequence (0 = none). Gapless from 1.
    pub last_report_sequence: u64,
    /// Latest reported status per capture capability.
    pub coverage: Vec<CoverageRecord>,
    /// Set while the most recent owner-related report is `contact_lost`: the
    /// last accepted state stays visible but is stale/unknown.
    pub contact_lost_since: Option<DateTime<Utc>>,
    /// Requests without a `declined` or `outcome_observed` report.
    pub pending_requests: Vec<PendingRequest>,
    /// Number of typed redaction gaps across the run's reports.
    pub redaction_count: u64,
    /// Recorded prunes that removed this run's report/request rows.
    pub pruned_by: Vec<Uuid>,
}

/// A redaction gap located at a report position.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LocatedGap {
    pub position: RecordPosition,
    pub gap: RedactionGap,
}

/// Recorded retention prune.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PruneRecord {
    pub prune_id: Uuid,
    pub executed_at: DateTime<Utc>,
    pub retention_days: u32,
    pub cutoff: DateTime<Utc>,
    pub run_ids: Vec<Uuid>,
    pub reports_deleted: u64,
    pub requests_deleted: u64,
}

/// Redacted export of one run's merged records.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunExport {
    pub export_version: u32,
    pub run_id: Uuid,
    pub exported_at: DateTime<Utc>,
    pub records: Vec<RunRecord>,
    /// Gaps for legacy events (legacy rows have no envelope to carry them).
    /// Report gaps are inside each report's `redactions`.
    pub legacy_redactions: Vec<LocatedGap>,
    /// Prunes that removed records of this run before the export.
    pub pruned_by: Vec<Uuid>,
}

pub const RUN_EXPORT_VERSION: u32 = 1;

/// Owner, workflow revision and mode pinned by a run's first report (DEC-021).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunContext {
    pub run_id: Uuid,
    pub owner: OwnerIdentity,
    pub workflow_id: Uuid,
    pub workflow_revision: u32,
    pub mode: RecordMode,
    pub report_count: u64,
    pub last_report_sequence: u64,
    pub last_received_at: DateTime<Utc>,
}

impl RunContext {
    fn conflict_field(&self, report: &ReportEnvelope) -> Option<&'static str> {
        if self.owner.harness != report.owner.harness || self.owner.session_id != report.owner.session_id {
            Some("owner")
        } else if self.workflow_id != report.workflow_id {
            Some("workflow_id")
        } else if self.workflow_revision != report.workflow_revision {
            Some("workflow_revision")
        } else if self.mode != report.mode {
            Some("mode")
        } else {
            None
        }
    }
}

/// Shared recording/inspection service over one database handle.
pub struct Recorder<'db> {
    db: &'db Db,
    /// Sensitive environment values removed wherever they appear.
    env_values: Vec<(String, String)>,
}

impl<'db> Recorder<'db> {
    /// Recorder that redacts the sensitive variables of this process's environment.
    pub fn new(db: &'db Db) -> Self {
        Self { db, env_values: sensitive_process_env() }
    }

    /// Replace the environment values to redact (names are recorded as rule ids;
    /// values never are). Used by adapters forwarding a harness environment and tests.
    pub fn with_env_values(mut self, env_values: Vec<(String, String)>) -> Self {
        self.env_values = env_values;
        self
    }

    /// The project's capture policy (default: no transcript content, keep forever).
    pub fn capture_policy(&self) -> Result<CapturePolicy, RecordError> {
        match SettingsRepository::new(self.db).get_setting(CAPTURE_POLICY_SETTING)? {
            Some(v) => Ok(serde_json::from_value(v)?),
            None => Ok(CapturePolicy::default()),
        }
    }

    /// Validate (compile) and store the project's capture policy.
    pub fn set_capture_policy(&self, policy: &CapturePolicy) -> Result<(), RecordError> {
        Redactor::new(policy, Vec::new())?;
        SettingsRepository::new(self.db)
            .set_setting(CAPTURE_POLICY_SETTING, &serde_json::to_value(policy)?)?;
        Ok(())
    }

    fn redactor(&self) -> Result<(CapturePolicy, Redactor), RecordError> {
        let policy = self.capture_policy()?;
        let redactor = Redactor::new(&policy, self.env_values.clone())?;
        Ok((policy, redactor))
    }

    fn begin_immediate(&self) -> Result<Transaction<'_>, rusqlite::Error> {
        Transaction::new_unchecked(self.db.conn(), TransactionBehavior::Immediate)
    }

    /// Redact, validate and durably append one report.
    ///
    /// The report is sanitized with the project capture policy first; only the
    /// redacted form is validated, compared and stored. Invalid reports and
    /// identity conflicts return an error and write nothing. An identical retry
    /// is acknowledged with the original sequence.
    pub fn append_report(&self, report: &ReportEnvelope) -> Result<AppendAck, RecordError> {
        let (policy, redactor) = self.redactor()?;
        let mut sanitized = report.clone();
        redactor.sanitize_report(&policy, &mut sanitized);
        let report = &sanitized;
        report.validate()?;
        let envelope_json = serde_json::to_string(report)?;

        let tx = self.begin_immediate()?;
        let existing: Option<(String, i64)> = tx
            .query_row(
                "SELECT envelope_json, sequence FROM reports WHERE report_id = ?1",
                params![report.report_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;

        if let Some((json, sequence)) = existing {
            let stored: ReportEnvelope = serde_json::from_str(&json)?;
            return match ReportEnvelope::classify_duplicate(Some(&stored), report) {
                DuplicateCheck::Duplicate => Ok(AppendAck::Duplicate { sequence: sequence as u64 }),
                _ => Err(RecordError::Conflict(report.report_id.clone())),
            };
            // `tx` drops here and rolls back: nothing was written.
        }

        let run_id = report.run_id.to_string();
        // One owner, workflow revision and mode per run (DEC-021); checked inside
        // the write transaction so concurrent openers cannot both win.
        let first: Option<String> = tx
            .query_row(
                "SELECT envelope_json FROM reports WHERE run_id = ?1 ORDER BY sequence LIMIT 1",
                params![run_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(json) = first {
            let ctx = context_from(serde_json::from_str(&json)?, 0, 0, Utc::now());
            if let Some(field) = ctx.conflict_field(report) {
                return Err(RecordError::RunContextConflict { run_id: report.run_id, field });
            }
        }
        let sequence: i64 = tx.query_row(
            "SELECT COALESCE(MAX(sequence), 0) + 1 FROM reports WHERE run_id = ?1",
            params![run_id],
            |r| r.get(0),
        )?;
        tx.execute(
            "INSERT INTO reports (report_id, run_id, sequence, schema_version, source_tier, mode, \
             body_kind, owner_session_id, task_cycle_id, envelope_json, received_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                report.report_id,
                run_id,
                sequence,
                report.schema_version,
                report.source.as_str(),
                mode_str(report),
                report.body.kind_str(),
                report.owner.session_id,
                report.task_cycle.as_ref().map(|c| c.cycle_id.to_string()),
                envelope_json,
                Utc::now().to_rfc3339(),
            ],
        )?;
        tx.commit()?;
        Ok(AppendAck::Appended { sequence: sequence as u64 })
    }

    /// Store a pending control request for its owner session. Same identity
    /// rules as reports, keyed by `request_id`.
    pub fn create_control_request(&self, request: &ControlRequest) -> Result<RequestAck, RecordError> {
        request.validate()?;
        let json = serde_json::to_string(request)?;
        let tx = self.begin_immediate()?;
        let existing: Option<String> = tx
            .query_row(
                "SELECT request_json FROM control_requests WHERE request_id = ?1",
                params![request.request_id.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(stored) = existing {
            let a: serde_json::Value = serde_json::from_str(&stored)?;
            let b = serde_json::to_value(request)?;
            return if a == b {
                Ok(RequestAck::Duplicate)
            } else {
                Err(RecordError::Conflict(request.request_id.to_string()))
            };
        }
        let action = serde_json::to_value(request.action)?;
        let origin = serde_json::to_value(request.origin)?;
        tx.execute(
            "INSERT INTO control_requests (request_id, run_id, owner_session_id, action, origin, \
             schema_version, request_json, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                request.request_id.to_string(),
                request.run_id.to_string(),
                request.owner_session_id,
                action.as_str(),
                origin.as_str(),
                request.schema_version,
                json,
                request.created_at.to_rfc3339(),
            ],
        )?;
        tx.commit()?;
        Ok(RequestAck::Created)
    }

    /// Sequence of an already stored report identity, if any. Lets producers
    /// with deterministic report ids skip re-sending (e.g. hook delivery records).
    pub fn report_sequence(&self, report_id: &str) -> Result<Option<u64>, RecordError> {
        Ok(self
            .db
            .conn()
            .query_row("SELECT sequence FROM reports WHERE report_id = ?1", params![report_id], |r| {
                r.get::<_, i64>(0)
            })
            .optional()?
            .map(|s| s as u64))
    }

    /// Pinned context of a run, or `None` when it has no reports.
    pub fn run_context(&self, run_id: Uuid) -> Result<Option<RunContext>, RecordError> {
        let conn = self.db.conn();
        let row: Option<(i64, i64, String)> = conn
            .query_row(
                "SELECT COUNT(*), MAX(sequence), MAX(received_at) FROM reports WHERE run_id = ?1 \
                 HAVING COUNT(*) > 0",
                params![run_id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((count, last, received)) = row else { return Ok(None) };
        let json: String = conn.query_row(
            "SELECT envelope_json FROM reports WHERE run_id = ?1 ORDER BY sequence LIMIT 1",
            params![run_id.to_string()],
            |r| r.get(0),
        )?;
        Ok(Some(context_from(serde_json::from_str(&json)?, count as u64, last as u64, parse_ts(&received))))
    }

    /// Every run with reports, most recently active first.
    pub fn list_runs(&self) -> Result<Vec<RunContext>, RecordError> {
        let mut stmt = self.db.conn().prepare(
            "SELECT run_id FROM reports GROUP BY run_id ORDER BY MAX(received_at) DESC, run_id",
        )?;
        let ids = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        let mut out = Vec::new();
        for id in ids.iter().filter_map(|s| s.parse::<Uuid>().ok()) {
            if let Some(ctx) = self.run_context(id)? {
                out.push(ctx);
            }
        }
        Ok(out)
    }

    /// The run an owner session most recently reported to (hook association).
    pub fn latest_run_for_session(&self, session_id: &str) -> Result<Option<RunContext>, RecordError> {
        let run: Option<String> = self
            .db
            .conn()
            .query_row(
                "SELECT run_id FROM reports WHERE owner_session_id = ?1 \
                 ORDER BY received_at DESC, sequence DESC LIMIT 1",
                params![session_id],
                |r| r.get(0),
            )
            .optional()?;
        match run.and_then(|r| r.parse().ok()) {
            Some(id) => self.run_context(id),
            None => Ok(None),
        }
    }

    /// One stored control request by id.
    pub fn control_request(&self, request_id: Uuid) -> Result<Option<ControlRequest>, RecordError> {
        let json: Option<String> = self
            .db
            .conn()
            .query_row(
                "SELECT request_json FROM control_requests WHERE request_id = ?1",
                params![request_id.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        json.map(|j| Ok(serde_json::from_str(&j)?)).transpose()
    }

    /// Unresolved control requests addressed to an owner session, across runs.
    pub fn pending_requests_for_session(&self, session_id: &str) -> Result<Vec<PendingRequest>, RecordError> {
        let mut stmt = self.db.conn().prepare(
            "SELECT DISTINCT run_id FROM control_requests WHERE owner_session_id = ?1 ORDER BY run_id",
        )?;
        let runs = stmt
            .query_map(params![session_id], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        let mut out = Vec::new();
        for run in runs.iter().filter_map(|s| s.parse::<Uuid>().ok()) {
            out.extend(
                self.inspect_run(run)?
                    .pending_requests
                    .into_iter()
                    .filter(|p| p.request.owner_session_id == session_id),
            );
        }
        Ok(out)
    }

    /// Reports for a run with sequence greater than `after`, ascending.
    pub fn reports_after(
        &self,
        run_id: Uuid,
        after: u64,
        limit: u32,
    ) -> Result<Vec<(u64, ReportEnvelope, DateTime<Utc>)>, RecordError> {
        let mut stmt = self.db.conn().prepare(
            "SELECT sequence, envelope_json, received_at FROM reports \
             WHERE run_id = ?1 AND sequence > ?2 ORDER BY sequence ASC LIMIT ?3",
        )?;
        let rows = stmt
            .query_map(params![run_id.to_string(), after as i64, limit], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        rows.into_iter()
            .map(|(seq, json, received)| {
                Ok((seq as u64, serde_json::from_str(&json)?, parse_ts(&received)))
            })
            .collect()
    }

    /// Merged legacy + report view after `cursor`, at most `limit` records.
    /// Legacy events come first, then reports (see `RecordPosition`).
    pub fn run_records(
        &self,
        run_id: Uuid,
        cursor: RecordCursor,
        limit: u32,
    ) -> Result<Vec<RunRecord>, RecordError> {
        let mut out = Vec::new();
        let legacy = EventRepository::new(self.db)
            .list_events_for_run(run_id, cursor.legacy.min(u32::MAX as u64) as u32, limit)?;
        // Legacy sequences are gapless from 1 per run, so offset == sequence - 1.
        for (i, event) in legacy.into_iter().enumerate() {
            out.push(RunRecord {
                position: RecordPosition::Legacy(cursor.legacy + i as u64 + 1),
                provenance: Provenance::Legacy,
                item: RecordItem::Legacy { event },
            });
        }
        let remaining = limit.saturating_sub(out.len() as u32);
        if remaining > 0 {
            for (seq, report, received_at) in self.reports_after(run_id, cursor.report, remaining)? {
                out.push(RunRecord {
                    position: RecordPosition::Report(seq),
                    provenance: report.provenance(),
                    item: RecordItem::Report { report, received_at },
                });
            }
        }
        Ok(out)
    }

    /// Reports recorded for one ralphloop task cycle, in per-run order.
    pub fn task_cycle_reports(&self, cycle_id: Uuid) -> Result<Vec<ReportEnvelope>, RecordError> {
        let mut stmt = self.db.conn().prepare(
            "SELECT envelope_json FROM reports WHERE task_cycle_id = ?1 ORDER BY run_id, sequence",
        )?;
        let rows = stmt
            .query_map(params![cycle_id.to_string()], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        rows.iter().map(|j| Ok(serde_json::from_str(j)?)).collect()
    }

    /// Derive inspection state for a run from stored records only.
    pub fn inspect_run(&self, run_id: Uuid) -> Result<RunInspection, RecordError> {
        let conn = self.db.conn();
        let legacy_event_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM events WHERE run_id = ?1",
            params![run_id.to_string()],
            |r| r.get(0),
        )?;

        let reports = self.reports_after(run_id, 0, u32::MAX)?;
        let mut coverage: BTreeMap<String, CoverageRecord> = BTreeMap::new();
        let mut contact_lost_since = None;
        let mut phases: BTreeMap<Uuid, ControlPhase> = BTreeMap::new();
        for (_, report, _) in &reports {
            for c in &report.coverage {
                coverage.insert(capability_key(c.capability), c.clone());
            }
            match &report.body {
                ReportBody::ContactLost { last_contact_at, .. } => {
                    contact_lost_since.get_or_insert(*last_contact_at);
                }
                ReportBody::Control { request_id, phase, .. } => {
                    phases.insert(*request_id, *phase);
                    contact_lost_since = None;
                }
                _ => contact_lost_since = None,
            }
        }

        let mut stmt = conn.prepare(
            "SELECT request_json FROM control_requests WHERE run_id = ?1 ORDER BY created_at, request_id",
        )?;
        let requests = stmt
            .query_map(params![run_id.to_string()], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        let mut pending_requests = Vec::new();
        for json in requests {
            let request: ControlRequest = serde_json::from_str(&json)?;
            let last_phase = phases.get(&request.request_id).copied();
            if !matches!(last_phase, Some(ControlPhase::Declined | ControlPhase::OutcomeObserved)) {
                pending_requests.push(PendingRequest { request, last_phase });
            }
        }

        Ok(RunInspection {
            run_id,
            legacy_event_count: legacy_event_count as u64,
            report_count: reports.len() as u64,
            last_report_sequence: reports.last().map(|(s, _, _)| *s).unwrap_or(0),
            coverage: coverage.into_values().collect(),
            contact_lost_since,
            pending_requests,
            redaction_count: reports.iter().map(|(_, r, _)| r.redactions.len() as u64).sum(),
            pruned_by: self.pruned_by(run_id)?,
        })
    }

    /// Typed redaction gaps of a run's stored reports, in report order.
    pub fn redaction_gaps(&self, run_id: Uuid) -> Result<Vec<LocatedGap>, RecordError> {
        Ok(self
            .reports_after(run_id, 0, u32::MAX)?
            .into_iter()
            .flat_map(|(seq, report, _)| {
                report
                    .redactions
                    .into_iter()
                    .map(move |gap| LocatedGap { position: RecordPosition::Report(seq), gap })
            })
            .collect())
    }

    fn pruned_by(&self, run_id: Uuid) -> Result<Vec<Uuid>, RecordError> {
        let mut stmt = self.db.conn().prepare(
            "SELECT p.prune_id FROM pruned_runs p JOIN retention_prunes r ON r.prune_id = p.prune_id \
             WHERE p.run_id = ?1 ORDER BY r.executed_at",
        )?;
        let ids = stmt
            .query_map(params![run_id.to_string()], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ids.iter().filter_map(|s| s.parse().ok()).collect())
    }

    /// Export a run's merged records with the current redaction applied again,
    /// including to legacy events, which were stored before redaction existed.
    pub fn export_run(&self, run_id: Uuid) -> Result<RunExport, RecordError> {
        let (policy, redactor) = self.redactor()?;
        let mut records = self.run_records(run_id, RecordCursor::default(), u32::MAX)?;
        let mut legacy_redactions = Vec::new();
        for record in &mut records {
            match &mut record.item {
                RecordItem::Report { report, .. } => redactor.sanitize_report(&policy, report),
                RecordItem::Legacy { event } => {
                    let mut gaps = Vec::new();
                    redactor.redact_value(&mut event.payload, "/payload", &mut gaps);
                    legacy_redactions.extend(
                        gaps.into_iter().map(|gap| LocatedGap { position: record.position, gap }),
                    );
                }
            }
        }
        Ok(RunExport {
            export_version: RUN_EXPORT_VERSION,
            run_id,
            exported_at: Utc::now(),
            records,
            legacy_redactions,
            pruned_by: self.pruned_by(run_id)?,
        })
    }

    /// Delete report and control request rows of runs whose newest record is
    /// older than `now - retention_days`, and record the prune. Runs with any
    /// newer record are kept whole (per-run sequences stay gapless). Legacy
    /// desktop `events`/`runs` rows are not touched.
    pub fn prune(&self, now: DateTime<Utc>) -> Result<PruneRecord, RecordError> {
        let retention_days = self.capture_policy()?.retention_days.ok_or(RecordError::NoRetentionPolicy)?;
        let cutoff = now - chrono::Duration::days(i64::from(retention_days));

        let tx = self.begin_immediate()?;
        let mut newest: BTreeMap<String, DateTime<Utc>> = BTreeMap::new();
        {
            let mut stmt = tx.prepare(
                "SELECT run_id, received_at FROM reports \
                 UNION ALL SELECT run_id, created_at FROM control_requests",
            )?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                .collect::<Result<Vec<_>, _>>()?;
            for (run, ts) in rows {
                let ts = parse_ts(&ts);
                let e = newest.entry(run).or_insert(ts);
                *e = (*e).max(ts);
            }
        }
        let expired: Vec<String> =
            newest.into_iter().filter(|(_, ts)| *ts < cutoff).map(|(run, _)| run).collect();

        let prune_id = Uuid::new_v4();
        let mut reports_deleted = 0u64;
        let mut requests_deleted = 0u64;
        tx.execute(
            "INSERT INTO retention_prunes (prune_id, executed_at, retention_days, cutoff, \
             reports_deleted, requests_deleted) VALUES (?1, ?2, ?3, ?4, 0, 0)",
            params![prune_id.to_string(), now.to_rfc3339(), retention_days, cutoff.to_rfc3339()],
        )?;
        for run in &expired {
            reports_deleted += tx.execute("DELETE FROM reports WHERE run_id = ?1", params![run])? as u64;
            requests_deleted +=
                tx.execute("DELETE FROM control_requests WHERE run_id = ?1", params![run])? as u64;
            tx.execute(
                "INSERT INTO pruned_runs (run_id, prune_id) VALUES (?1, ?2)",
                params![run, prune_id.to_string()],
            )?;
        }
        tx.execute(
            "UPDATE retention_prunes SET reports_deleted = ?2, requests_deleted = ?3 WHERE prune_id = ?1",
            params![prune_id.to_string(), reports_deleted as i64, requests_deleted as i64],
        )?;
        tx.commit()?;

        Ok(PruneRecord {
            prune_id,
            executed_at: now,
            retention_days,
            cutoff,
            run_ids: expired.iter().filter_map(|r| r.parse().ok()).collect(),
            reports_deleted,
            requests_deleted,
        })
    }

    /// Every recorded prune, oldest first.
    pub fn prune_history(&self) -> Result<Vec<PruneRecord>, RecordError> {
        let conn = self.db.conn();
        let mut stmt = conn.prepare(
            "SELECT prune_id, executed_at, retention_days, cutoff, reports_deleted, requests_deleted \
             FROM retention_prunes ORDER BY executed_at, prune_id",
        )?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut out = Vec::new();
        for (id, executed, days, cutoff, reports, requests) in rows {
            let mut stmt = conn.prepare("SELECT run_id FROM pruned_runs WHERE prune_id = ?1 ORDER BY run_id")?;
            let run_ids = stmt
                .query_map(params![id], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?
                .iter()
                .filter_map(|s| s.parse().ok())
                .collect();
            out.push(PruneRecord {
                prune_id: id.parse().unwrap_or_default(),
                executed_at: parse_ts(&executed),
                retention_days: days as u32,
                cutoff: parse_ts(&cutoff),
                run_ids,
                reports_deleted: reports as u64,
                requests_deleted: requests as u64,
            });
        }
        Ok(out)
    }
}

fn context_from(first: ReportEnvelope, count: u64, last: u64, received: DateTime<Utc>) -> RunContext {
    RunContext {
        run_id: first.run_id,
        owner: first.owner,
        workflow_id: first.workflow_id,
        workflow_revision: first.workflow_revision,
        mode: first.mode,
        report_count: count,
        last_report_sequence: last,
        last_received_at: received,
    }
}

fn mode_str(report: &ReportEnvelope) -> &'static str {
    match report.mode {
        event_model::report::RecordMode::Real => "real",
        event_model::report::RecordMode::Simulation => "simulation",
    }
}

fn capability_key(c: CaptureCapability) -> String {
    serde_json::to_value(c)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

fn parse_ts(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s)
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_default()
}
