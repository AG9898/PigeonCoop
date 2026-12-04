// Versioned assistant report and evidence contract (EVENT-900, DEC-014/DEC-017/DEC-018).
//
// Wire schema: schemas/assistant-report.v1.schema.json and
// schemas/control-request.v1.schema.json. Examples: schemas/examples/.
// Contract prose: docs/EVENT_SCHEMA.md §7 and docs/INTEGRATION_CONTRACT.md.
//
// These types describe records submitted by skill/CLI/MCP/hook producers. They do
// not replace the legacy `RunEvent` envelope: legacy rows keep no source tier and
// are projected with `Provenance::Legacy` (no invented ownership or coverage).

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use crate::worker_summary::{WorkerSummary, WorkerSummaryError};

/// Current version of the assistant report envelope.
pub const REPORT_SCHEMA_VERSION: u32 = 1;
/// Current version of the control request record.
pub const CONTROL_REQUEST_SCHEMA_VERSION: u32 = 1;

const MAX_REPORT_ID_LEN: usize = 200;

// ---------------------------------------------------------------------------
// Source tier and provenance
// ---------------------------------------------------------------------------

/// How a recorded item entered the system (DEC-017). Every report carries
/// exactly one tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceTier {
    /// Harness lifecycle hook payload, captured independently of model claims.
    Hook,
    /// Harness session transcript; may be partial or rotated.
    Transcript,
    /// File, diff or check output collected from disk by an adapter.
    Artifact,
    /// Skill/CLI/MCP report submitted by the assistant: an assertion only.
    AssistantReport,
}

impl SourceTier {
    pub fn as_str(self) -> &'static str {
        match self {
            SourceTier::Hook => "hook",
            SourceTier::Transcript => "transcript",
            SourceTier::Artifact => "artifact",
            SourceTier::AssistantReport => "assistant_report",
        }
    }

    /// `assistant_report` items are never presented as captured evidence.
    pub fn is_captured_evidence(self) -> bool {
        !matches!(self, SourceTier::AssistantReport)
    }
}

/// Provenance as shown by projections. Legacy desktop rows (the `events` table)
/// have no recorded source; they are labelled `Legacy`, never assigned a tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "provenance", rename_all = "snake_case")]
pub enum Provenance {
    Legacy,
    Recorded { source: SourceTier },
}

// ---------------------------------------------------------------------------
// Owner identity and mode
// ---------------------------------------------------------------------------

/// Supported v1 harnesses (DEC-017).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Harness {
    ClaudeCode,
    Codex,
}

/// The assistant session that owns execution of a run. Distinct from MCP host,
/// CLI and viewer process identities.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnerIdentity {
    pub harness: Harness,
    /// Harness version string as reported by the harness, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness_version: Option<String>,
    /// Harness session id of the owning assistant session.
    pub session_id: String,
    /// Session id of the worker that produced this record, when it is not the owner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worker_session_id: Option<String>,
}

/// Mode of a recorded item. `Replay` is deliberately absent: replay is a
/// read-only view over stored records (`ViewMode::Replay`) and is never written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordMode {
    /// Work dispatched by an assistant owner against a real workspace.
    Real,
    /// Mock-only driver output. Never implies edits, checks or human approval.
    Simulation,
}

/// How a client is presenting records. Orthogonal to `RecordMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewMode {
    /// Following newly appended records.
    Live,
    /// Read-only projection of stored records at a chosen position.
    Replay,
}

// ---------------------------------------------------------------------------
// Coverage, redaction, evidence, task cycles
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureCapability {
    SessionLifecycle,
    ToolUse,
    SubagentLifecycle,
    Transcript,
    FileChanges,
    CommandOutput,
    ControlDelivery,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoverageStatus {
    Captured,
    Partial,
    Missing,
    Unknown,
}

/// Capture coverage for one capability. Separate from execution status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoverageRecord {
    pub capability: CaptureCapability,
    pub status: CoverageStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RedactionReason {
    SecretPattern,
    UserPattern,
    PathGlob,
    EnvironmentValue,
}

/// Typed gap recording content removed before persistence. Replay and exports
/// surface these; redacted content is never presented as complete.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RedactionGap {
    /// JSON pointer (RFC 6901) into the report, e.g. `/body/payload/stdout`.
    pub field_path: String,
    pub reason: RedactionReason,
    /// Identifier of the matching rule (never the secret or the pattern text).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed_bytes: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceKind {
    File,
    Diff,
    CheckOutput,
    TranscriptSpan,
    HookPayload,
}

/// Reference to collected evidence. A reference in an `assistant_report` is
/// still only a claim until the referenced item is captured.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvidenceRef {
    pub kind: EvidenceKind,
    /// Workspace-relative path, artifact id or transcript locator.
    pub locator: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

/// Git worktree used by one task cycle (DEC-017 §6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorktreeRef {
    pub base_commit: String,
    pub branch: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// One bounded ralphloop cycle. Distinct from node retry attempts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskCycleRef {
    pub cycle_id: Uuid,
    /// 1-based cycle number within the loop.
    pub iteration: u32,
    pub task_id: String,
    pub worktree: WorktreeRef,
}

// ---------------------------------------------------------------------------
// Control requests
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlAction {
    Approve,
    Reject,
    Cancel,
    Pause,
    Resume,
}

/// Client surface that created a control request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestOrigin {
    Cli,
    Mcp,
    Desktop,
    Terminal,
}

/// A pending request to the owning assistant session (DEC-017 §4). A request is
/// not evidence about execution, so it has an origin rather than a source tier.
/// Delivery, acknowledgment and outcome are separate `ReportBody::Control` reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlRequest {
    pub schema_version: u32,
    pub request_id: Uuid,
    pub run_id: Uuid,
    /// Owner session the request is addressed to.
    pub owner_session_id: String,
    pub action: ControlAction,
    pub origin: RequestOrigin,
    /// Human actor making the request.
    pub actor: String,
    /// Reviewed task/artifact revision the decision applies to, when relevant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_revision: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub created_at: DateTime<Utc>,
}

impl ControlRequest {
    pub fn validate(&self) -> Result<(), ReportValidationError> {
        if self.schema_version != CONTROL_REQUEST_SCHEMA_VERSION {
            return Err(ReportValidationError::UnsupportedVersion(self.schema_version));
        }
        require_non_empty("owner_session_id", &self.owner_session_id)?;
        require_non_empty("actor", &self.actor)?;
        Ok(())
    }
}

/// Phases reported after a request is created. `Requested` is the
/// `ControlRequest` record itself and is not a report phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlPhase {
    /// A harness hook surfaced the request to the owner session.
    Delivered,
    /// The owner accepted the request. Not proof that it took effect.
    Acknowledged,
    /// The owner refused the request.
    Declined,
    /// The owner reported what actually happened.
    OutcomeObserved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlOutcome {
    Applied,
    NotApplied,
    Unknown,
}

// ---------------------------------------------------------------------------
// Report envelope and body
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ReportBody {
    /// Workflow/run/node/command/... activity using the existing event-type
    /// vocabulary (EVENT_SCHEMA.md §3).
    Activity {
        event_type: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        node_id: Option<Uuid>,
        payload: serde_json::Value,
    },
    /// Validated ralphloop worker summary for the envelope's task cycle.
    WorkerSummary { summary: WorkerSummary },
    /// Progress of a `ControlRequest` after creation.
    Control {
        request_id: Uuid,
        phase: ControlPhase,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        outcome: Option<ControlOutcome>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    /// Lost contact with the owner. Coverage information only: never a run or
    /// node lifecycle outcome.
    ContactLost {
        last_contact_at: DateTime<Utc>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    /// Coverage-only report (capabilities in the envelope's `coverage`).
    Coverage,
}

impl ReportBody {
    pub fn kind_str(&self) -> &'static str {
        match self {
            ReportBody::Activity { .. } => "activity",
            ReportBody::WorkerSummary { .. } => "worker_summary",
            ReportBody::Control { .. } => "control",
            ReportBody::ContactLost { .. } => "contact_lost",
            ReportBody::Coverage => "coverage",
        }
    }
}

/// Versioned envelope for every report appended through the shared recorder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportEnvelope {
    pub schema_version: u32,
    /// Producer-assigned idempotency key, unique per project database.
    pub report_id: String,
    pub source: SourceTier,
    pub mode: RecordMode,
    pub owner: OwnerIdentity,
    pub run_id: Uuid,
    pub workflow_id: Uuid,
    /// Pinned workflow definition version.
    pub workflow_revision: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_cycle: Option<TaskCycleRef>,
    /// Producer clock. Replay order uses the recorder-assigned sequence instead.
    pub produced_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub causation_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub correlation_id: Option<Uuid>,
    pub body: ReportBody,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<EvidenceRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub redactions: Vec<RedactionGap>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub coverage: Vec<CoverageRecord>,
}

#[derive(Debug, Error, PartialEq)]
pub enum ReportValidationError {
    #[error("unsupported schema_version {0}")]
    UnsupportedVersion(u32),
    #[error("field `{0}` must not be empty")]
    Empty(&'static str),
    #[error("report_id exceeds {MAX_REPORT_ID_LEN} characters")]
    ReportIdTooLong,
    #[error("field `{0}` is not a lowercase hex digest of the required length")]
    BadDigest(&'static str),
    #[error("task_cycle.iteration must be >= 1")]
    ZeroIteration,
    #[error("simulation records must use source `assistant_report` and carry no evidence")]
    SimulationEvidence,
    #[error("worker_summary reports require source `assistant_report` and a task_cycle")]
    WorkerSummaryContext,
    #[error("worker summary does not match task_cycle ({0})")]
    WorkerSummaryCycleMismatch(&'static str),
    #[error("invalid worker summary: {0}")]
    WorkerSummary(#[from] WorkerSummaryError),
    #[error("control `delivered` reports must use source `hook`")]
    DeliveryNotFromHook,
    #[error("control `outcome` is required for and only allowed with phase `outcome_observed`")]
    ControlOutcomeMismatch,
    #[error("coverage lists capability more than once")]
    DuplicateCoverage,
}

fn require_non_empty(field: &'static str, value: &str) -> Result<(), ReportValidationError> {
    if value.trim().is_empty() {
        Err(ReportValidationError::Empty(field))
    } else {
        Ok(())
    }
}

pub(crate) fn is_hex(value: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&value.len())
        && value.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl ReportEnvelope {
    pub fn provenance(&self) -> Provenance {
        Provenance::Recorded { source: self.source }
    }

    /// Validate shape and cross-field rules before append. Rejected reports must
    /// not touch persisted state.
    pub fn validate(&self) -> Result<(), ReportValidationError> {
        use ReportValidationError as E;

        if self.schema_version != REPORT_SCHEMA_VERSION {
            return Err(E::UnsupportedVersion(self.schema_version));
        }
        require_non_empty("report_id", &self.report_id)?;
        if self.report_id.len() > MAX_REPORT_ID_LEN {
            return Err(E::ReportIdTooLong);
        }
        require_non_empty("owner.session_id", &self.owner.session_id)?;

        if let Some(cycle) = &self.task_cycle {
            if cycle.iteration == 0 {
                return Err(E::ZeroIteration);
            }
            require_non_empty("task_cycle.task_id", &cycle.task_id)?;
            require_non_empty("task_cycle.worktree.branch", &cycle.worktree.branch)?;
            if !is_hex(&cycle.worktree.base_commit, 7, 64) {
                return Err(E::BadDigest("task_cycle.worktree.base_commit"));
            }
        }

        if self.mode == RecordMode::Simulation
            && (self.source != SourceTier::AssistantReport || !self.evidence.is_empty())
        {
            return Err(E::SimulationEvidence);
        }

        for ev in &self.evidence {
            require_non_empty("evidence.locator", &ev.locator)?;
            if let Some(d) = &ev.sha256 {
                if !is_hex(d, 64, 64) {
                    return Err(E::BadDigest("evidence.sha256"));
                }
            }
        }
        for gap in &self.redactions {
            require_non_empty("redactions.field_path", &gap.field_path)?;
        }
        let mut seen = HashSet::new();
        if !self.coverage.iter().all(|c| seen.insert(c.capability)) {
            return Err(E::DuplicateCoverage);
        }

        match &self.body {
            ReportBody::Activity { event_type, .. } => {
                require_non_empty("body.event_type", event_type)?;
            }
            ReportBody::WorkerSummary { summary } => {
                let cycle = match (&self.task_cycle, self.source) {
                    (Some(c), SourceTier::AssistantReport) => c,
                    _ => return Err(E::WorkerSummaryContext),
                };
                summary.validate()?;
                if summary.task_id.as_deref() != Some(cycle.task_id.as_str()) {
                    return Err(E::WorkerSummaryCycleMismatch("task_id"));
                }
                if summary.base_commit != cycle.worktree.base_commit {
                    return Err(E::WorkerSummaryCycleMismatch("base_commit"));
                }
                if summary.branch != cycle.worktree.branch {
                    return Err(E::WorkerSummaryCycleMismatch("branch"));
                }
            }
            ReportBody::Control { phase, outcome, .. } => {
                if *phase == ControlPhase::Delivered && self.source != SourceTier::Hook {
                    return Err(E::DeliveryNotFromHook);
                }
                if (*phase == ControlPhase::OutcomeObserved) != outcome.is_some() {
                    return Err(E::ControlOutcomeMismatch);
                }
            }
            ReportBody::ContactLost { .. } | ReportBody::Coverage => {}
        }
        Ok(())
    }

    /// Classify an incoming report against a stored report with the same
    /// `report_id` (DEC-018). Identical content is an idempotent retry;
    /// different content under the same identity is a conflict and is rejected.
    pub fn classify_duplicate(existing: Option<&ReportEnvelope>, incoming: &ReportEnvelope) -> DuplicateCheck {
        match existing {
            None => DuplicateCheck::New,
            Some(prev) if prev.report_id != incoming.report_id => DuplicateCheck::New,
            Some(prev) => {
                // Compare canonical JSON values so key order and omitted
                // defaults do not create false conflicts.
                let a = serde_json::to_value(prev).ok();
                let b = serde_json::to_value(incoming).ok();
                if a.is_some() && a == b {
                    DuplicateCheck::Duplicate
                } else {
                    DuplicateCheck::Conflict
                }
            }
        }
    }
}

/// Result of comparing a report against the stored record with its identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DuplicateCheck {
    /// No stored report with this identity: validate and append.
    New,
    /// Retried delivery of identical content: acknowledge, append nothing.
    Duplicate,
    /// Same identity, different content: reject, append nothing.
    Conflict,
}
