// Versioned ralphloop worker summary (EVENT-900, DEC-017 §5).
//
// Wire schema: schemas/worker-summary.v1.schema.json. Examples:
// schemas/examples/worker-summary/. The Rust validation mirrors the schema so
// schema-constrained harness output and Rust ingestion accept the same documents.
// A summary is the worker's own claim (`assistant_report` tier), not evidence.

use serde::{Deserialize, Deserializer, Serialize};
use thiserror::Error;

use crate::report::is_hex;

pub const WORKER_SUMMARY_SCHEMA_VERSION: u32 = 1;

/// Deserialize a field that must be present but may be `null`.
fn required_nullable<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkerStatus {
    Success,
    Failure,
    Blocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckOutcome {
    Passed,
    Failed,
    Skipped,
    NotRun,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckResult {
    pub command: String,
    pub outcome: CheckOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocsStatus {
    Updated,
    NotApplicable,
    Missing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocsOutcome {
    pub status: DocsStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkerSummary {
    pub schema_version: u32,
    /// Selected task, or `null` when the worker found no startable task.
    #[serde(deserialize_with = "required_nullable")]
    pub task_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_title: Option<String>,
    pub status: WorkerStatus,
    pub checks: Vec<CheckResult>,
    pub docs: DocsOutcome,
    /// Workspace-relative paths changed on the cycle branch.
    pub files_changed: Vec<String>,
    /// Commit the cycle worktree was created from.
    pub base_commit: String,
    /// Cycle worktree branch.
    pub branch: String,
    /// Commit at the branch tip after the cycle, when one was made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head_commit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit_message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_reason: Option<String>,
}

#[derive(Debug, Error, PartialEq)]
pub enum WorkerSummaryError {
    #[error("unsupported schema_version {0}")]
    UnsupportedVersion(u32),
    #[error("field `{0}` must not be empty")]
    Empty(&'static str),
    #[error("field `{0}` is not a 7-64 character lowercase hex commit")]
    BadCommit(&'static str),
    #[error("status `success` requires task_id, no failed checks, docs not missing and no failure_reason")]
    InconsistentSuccess,
    #[error("status `failure`/`blocked` requires a non-empty failure_reason")]
    MissingFailureReason,
}

impl WorkerSummary {
    pub fn validate(&self) -> Result<(), WorkerSummaryError> {
        use WorkerSummaryError as E;
        if self.schema_version != WORKER_SUMMARY_SCHEMA_VERSION {
            return Err(E::UnsupportedVersion(self.schema_version));
        }
        if matches!(&self.task_id, Some(t) if t.trim().is_empty()) {
            return Err(E::Empty("task_id"));
        }
        if self.branch.trim().is_empty() {
            return Err(E::Empty("branch"));
        }
        if !is_hex(&self.base_commit, 7, 64) {
            return Err(E::BadCommit("base_commit"));
        }
        if matches!(&self.head_commit, Some(h) if !is_hex(h, 7, 64)) {
            return Err(E::BadCommit("head_commit"));
        }
        if self.checks.iter().any(|c| c.command.trim().is_empty()) {
            return Err(E::Empty("checks.command"));
        }
        if self.files_changed.iter().any(|f| f.trim().is_empty()) {
            return Err(E::Empty("files_changed"));
        }
        match self.status {
            WorkerStatus::Success => {
                if self.task_id.is_none()
                    || self.failure_reason.is_some()
                    || self.docs.status == DocsStatus::Missing
                    || self.checks.iter().any(|c| c.outcome == CheckOutcome::Failed)
                {
                    return Err(E::InconsistentSuccess);
                }
            }
            WorkerStatus::Failure | WorkerStatus::Blocked => {
                if !matches!(&self.failure_reason, Some(r) if !r.trim().is_empty()) {
                    return Err(E::MissingFailureReason);
                }
            }
        }
        Ok(())
    }
}
