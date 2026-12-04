/// Tests for the versioned assistant report contract (report.rs, worker_summary.rs).
///
/// The wire examples in `schemas/examples/` are shared with the JSON Schemas
/// (checked by `schemas/validate-examples.sh`); here Rust must accept every
/// `valid-*` example and reject every `invalid-*` example.
use crate::report::{
    ControlRequest, DuplicateCheck, Provenance, RecordMode, ReportBody, ReportEnvelope,
    ReportValidationError, SourceTier,
};
use crate::worker_summary::{WorkerSummary, WorkerSummaryError};

macro_rules! example {
    ($dir:literal, $file:literal) => {
        ($file, include_str!(concat!("../../../../schemas/examples/", $dir, "/", $file)))
    };
}

const SUMMARY_VALID: &[(&str, &str)] = &[
    example!("worker-summary", "valid-success.json"),
    example!("worker-summary", "valid-blocked-no-task.json"),
];
const SUMMARY_INVALID: &[(&str, &str)] = &[
    example!("worker-summary", "invalid-success-with-failed-check.json"),
    example!("worker-summary", "invalid-failure-without-reason.json"),
    example!("worker-summary", "invalid-missing-base-commit.json"),
    example!("worker-summary", "invalid-unknown-version.json"),
    example!("worker-summary", "invalid-missing-task-id.json"),
];
const REPORT_VALID: &[(&str, &str)] = &[
    example!("assistant-report", "valid-worker-summary.json"),
    example!("assistant-report", "valid-hook-activity-redacted.json"),
    example!("assistant-report", "valid-control-delivered.json"),
    example!("assistant-report", "valid-control-outcome.json"),
    example!("assistant-report", "valid-contact-lost.json"),
];
const REPORT_INVALID: &[(&str, &str)] = &[
    example!("assistant-report", "invalid-simulation-artifact.json"),
    example!("assistant-report", "invalid-delivered-not-hook.json"),
    example!("assistant-report", "invalid-outcome-missing.json"),
    example!("assistant-report", "invalid-summary-without-cycle.json"),
];

fn parse_summary(json: &str) -> Result<WorkerSummary, String> {
    let s: WorkerSummary = serde_json::from_str(json).map_err(|e| e.to_string())?;
    s.validate().map_err(|e| e.to_string())?;
    Ok(s)
}

fn parse_report(json: &str) -> Result<ReportEnvelope, String> {
    let r: ReportEnvelope = serde_json::from_str(json).map_err(|e| e.to_string())?;
    r.validate().map_err(|e| e.to_string())?;
    Ok(r)
}

fn valid_report() -> ReportEnvelope {
    parse_report(REPORT_VALID[0].1).unwrap()
}

// ---------------------------------------------------------------------------
// Shared examples agree with the JSON Schemas
// ---------------------------------------------------------------------------

#[test]
fn worker_summary_examples_match_schema_expectations() {
    for (name, json) in SUMMARY_VALID {
        parse_summary(json).unwrap_or_else(|e| panic!("{name} should be valid: {e}"));
    }
    for (name, json) in SUMMARY_INVALID {
        assert!(parse_summary(json).is_err(), "{name} should be rejected");
    }
}

#[test]
fn report_examples_match_schema_expectations() {
    for (name, json) in REPORT_VALID {
        parse_report(json).unwrap_or_else(|e| panic!("{name} should be valid: {e}"));
    }
    for (name, json) in REPORT_INVALID {
        assert!(parse_report(json).is_err(), "{name} should be rejected");
    }
}

#[test]
fn control_request_examples_match_schema_expectations() {
    let ok: ControlRequest = serde_json::from_str(include_str!(
        "../../../../schemas/examples/control-request/valid-cancel.json"
    ))
    .unwrap();
    ok.validate().unwrap();
    let bad = serde_json::from_str::<ControlRequest>(include_str!(
        "../../../../schemas/examples/control-request/invalid-unknown-action.json"
    ));
    assert!(bad.is_err());
}

#[test]
fn reports_round_trip_without_loss() {
    for (name, json) in REPORT_VALID {
        let r = parse_report(json).unwrap();
        let back: ReportEnvelope = serde_json::from_value(serde_json::to_value(&r).unwrap()).unwrap();
        assert_eq!(r, back, "{name}");
    }
}

// ---------------------------------------------------------------------------
// Source tiers and provenance
// ---------------------------------------------------------------------------

#[test]
fn assistant_reports_are_never_captured_evidence() {
    assert!(!SourceTier::AssistantReport.is_captured_evidence());
    for t in [SourceTier::Hook, SourceTier::Transcript, SourceTier::Artifact] {
        assert!(t.is_captured_evidence());
    }
    let r = valid_report();
    assert_eq!(r.provenance(), Provenance::Recorded { source: SourceTier::AssistantReport });
}

#[test]
fn source_tier_is_required_and_single_valued() {
    let mut v: serde_json::Value = serde_json::from_str(REPORT_VALID[0].1).unwrap();
    v.as_object_mut().unwrap().remove("source");
    assert!(serde_json::from_value::<ReportEnvelope>(v.clone()).is_err());
    v["source"] = serde_json::json!(["hook", "assistant_report"]);
    assert!(serde_json::from_value::<ReportEnvelope>(v).is_err());
}

#[test]
fn legacy_provenance_serializes_without_a_tier() {
    let v = serde_json::to_value(Provenance::Legacy).unwrap();
    assert_eq!(v, serde_json::json!({ "provenance": "legacy" }));
}

// ---------------------------------------------------------------------------
// Modes and lifecycle-neutral contact loss
// ---------------------------------------------------------------------------

#[test]
fn replay_is_not_a_record_mode() {
    assert!(serde_json::from_str::<RecordMode>("\"replay\"").is_err());
}

#[test]
fn simulation_records_cannot_carry_evidence_or_captured_tiers() {
    let mut r = valid_report();
    r.mode = RecordMode::Simulation;
    assert_eq!(r.validate(), Err(ReportValidationError::SimulationEvidence)); // has evidence
    r.evidence.clear();
    r.validate().unwrap();
    r.source = SourceTier::Hook;
    assert_eq!(r.validate(), Err(ReportValidationError::SimulationEvidence));
}

#[test]
fn contact_lost_is_not_a_lifecycle_event() {
    let r = parse_report(REPORT_VALID[4].1).unwrap();
    assert!(matches!(r.body, ReportBody::ContactLost { .. }));
    assert_eq!(r.body.kind_str(), "contact_lost");
}

// ---------------------------------------------------------------------------
// Worker summary/cycle agreement and redaction
// ---------------------------------------------------------------------------

#[test]
fn worker_summary_must_match_task_cycle() {
    let mut r = valid_report();
    r.task_cycle.as_mut().unwrap().worktree.base_commit = "deadbeef".into();
    assert_eq!(r.validate(), Err(ReportValidationError::WorkerSummaryCycleMismatch("base_commit")));

    let mut r = valid_report();
    r.task_cycle.as_mut().unwrap().task_id = "OTHER-1".into();
    assert_eq!(r.validate(), Err(ReportValidationError::WorkerSummaryCycleMismatch("task_id")));

    let mut r = valid_report();
    r.source = SourceTier::Hook;
    assert_eq!(r.validate(), Err(ReportValidationError::WorkerSummaryContext));
}

#[test]
fn worker_summary_failure_requires_reason() {
    let mut s = parse_summary(SUMMARY_VALID[1].1).unwrap();
    s.failure_reason = Some("  ".into());
    assert_eq!(s.validate(), Err(WorkerSummaryError::MissingFailureReason));
}

#[test]
fn redaction_gaps_are_preserved_in_records() {
    let r = parse_report(REPORT_VALID[1].1).unwrap();
    assert_eq!(r.redactions.len(), 1);
    let v = serde_json::to_value(&r).unwrap();
    assert_eq!(v["redactions"][0]["reason"], "secret_pattern");
    assert_eq!(v["redactions"][0]["field_path"], "/body/payload/stdout");
}

#[test]
fn duplicate_coverage_capability_is_rejected() {
    let mut r = parse_report(REPORT_VALID[1].1).unwrap();
    let first = r.coverage[0].clone();
    r.coverage.push(first);
    assert_eq!(r.validate(), Err(ReportValidationError::DuplicateCoverage));
}

// ---------------------------------------------------------------------------
// Duplicate identity
// ---------------------------------------------------------------------------

#[test]
fn identical_retry_is_duplicate_and_changed_content_conflicts() {
    let stored = valid_report();
    assert_eq!(ReportEnvelope::classify_duplicate(None, &stored), DuplicateCheck::New);

    // Same content re-serialized with different key order is still a duplicate.
    let reordered: ReportEnvelope = {
        let v = serde_json::to_value(&stored).unwrap();
        let mut pairs: Vec<_> = v.as_object().unwrap().clone().into_iter().collect();
        pairs.reverse();
        let obj: serde_json::Map<_, _> = pairs.into_iter().collect();
        serde_json::from_value(serde_json::Value::Object(obj)).unwrap()
    };
    assert_eq!(ReportEnvelope::classify_duplicate(Some(&stored), &reordered), DuplicateCheck::Duplicate);

    let mut changed = stored.clone();
    changed.workflow_revision += 1;
    assert_eq!(ReportEnvelope::classify_duplicate(Some(&stored), &changed), DuplicateCheck::Conflict);

    let mut other = stored.clone();
    other.report_id = "another-id".into();
    assert_eq!(ReportEnvelope::classify_duplicate(Some(&stored), &other), DuplicateCheck::New);
}

#[test]
fn unsupported_schema_version_is_rejected() {
    let mut r = valid_report();
    r.schema_version = 2;
    assert_eq!(r.validate(), Err(ReportValidationError::UnsupportedVersion(2)));
}
