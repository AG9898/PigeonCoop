/// Tests for the shared recording/inspection service (recording.rs, FOUND-900).
///
/// Most tests use in-memory SQLite. The contention test uses a temporary file
/// and several child processes (this test binary re-executed) because
/// multi-process write coordination is exactly what it verifies.
use std::path::PathBuf;
use std::process::Command;

use chrono::{TimeZone, Utc};
use uuid::Uuid;

use event_model::event::RunEvent;
use event_model::report::{
    CaptureCapability, ControlPhase, Harness, ControlRequest, CoverageStatus, Provenance, ReportBody,
    ReportEnvelope, SourceTier,
};

use crate::recording::{
    AppendAck, RecordCursor, RecordError, RecordItem, RecordPosition, Recorder, RequestAck,
};
use crate::repositories::EventRepository;
use crate::sqlite::Db;

const HOOK_ACTIVITY: &str =
    include_str!("../../../../schemas/examples/assistant-report/valid-hook-activity-redacted.json");
const CONTACT_LOST: &str =
    include_str!("../../../../schemas/examples/assistant-report/valid-contact-lost.json");
const CONTROL_OUTCOME: &str =
    include_str!("../../../../schemas/examples/assistant-report/valid-control-outcome.json");
const CANCEL_REQUEST: &str =
    include_str!("../../../../schemas/examples/control-request/valid-cancel.json");

fn activity(run_id: Uuid, report_id: &str) -> ReportEnvelope {
    let mut r: ReportEnvelope = serde_json::from_str(HOOK_ACTIVITY).unwrap();
    r.run_id = run_id;
    r.report_id = report_id.to_owned();
    // Same owner as the other fixtures: a run has exactly one owner (DEC-021).
    r.owner.harness = Harness::ClaudeCode;
    r.owner.session_id = "sess-7f3a".into();
    r
}

fn run_a() -> Uuid {
    "6f1c2f0e-8a5b-4c1e-9d2a-0b3c4d5e6f70".parse().unwrap()
}

fn report_rows(db: &Db) -> i64 {
    db.conn().query_row("SELECT COUNT(*) FROM reports", [], |r| r.get(0)).unwrap()
}

// ---------------------------------------------------------------------------
// Append: durability, idempotency, rejection
// ---------------------------------------------------------------------------

#[test]
fn append_assigns_gapless_per_run_sequences() {
    let db = Db::open_in_memory().unwrap();
    let rec = Recorder::new(&db);
    let other = Uuid::new_v4();
    assert_eq!(rec.append_report(&activity(run_a(), "a1")).unwrap(), AppendAck::Appended { sequence: 1 });
    assert_eq!(rec.append_report(&activity(other, "b1")).unwrap(), AppendAck::Appended { sequence: 1 });
    assert_eq!(rec.append_report(&activity(run_a(), "a2")).unwrap(), AppendAck::Appended { sequence: 2 });
    let seqs: Vec<u64> = rec.reports_after(run_a(), 0, 100).unwrap().iter().map(|r| r.0).collect();
    assert_eq!(seqs, vec![1, 2]);
}

#[test]
fn identical_retry_is_acknowledged_without_new_row() {
    let db = Db::open_in_memory().unwrap();
    let rec = Recorder::new(&db);
    let r = activity(run_a(), "retry-1");
    assert_eq!(rec.append_report(&r).unwrap(), AppendAck::Appended { sequence: 1 });
    assert_eq!(rec.append_report(&r).unwrap(), AppendAck::Duplicate { sequence: 1 });
    assert_eq!(report_rows(&db), 1);
}

#[test]
fn conflicting_content_under_same_id_is_rejected() {
    let db = Db::open_in_memory().unwrap();
    let rec = Recorder::new(&db);
    rec.append_report(&activity(run_a(), "c1")).unwrap();
    let mut changed = activity(run_a(), "c1");
    changed.workflow_revision = 4;
    assert!(matches!(rec.append_report(&changed), Err(RecordError::Conflict(id)) if id == "c1"));
    assert_eq!(report_rows(&db), 1);
    // The stored record is untouched.
    let stored = &rec.reports_after(run_a(), 0, 10).unwrap()[0].1;
    assert_eq!(stored.workflow_revision, 3);
}

#[test]
fn invalid_report_writes_nothing_and_leaves_projection_unchanged() {
    let db = Db::open_in_memory().unwrap();
    let rec = Recorder::new(&db);
    rec.append_report(&activity(run_a(), "ok")).unwrap();
    let before = rec.inspect_run(run_a()).unwrap();

    let mut bad = activity(run_a(), "bad");
    bad.schema_version = 2;
    // Would also change coverage if it were accepted.
    bad.coverage.clear();
    assert!(matches!(rec.append_report(&bad), Err(RecordError::Invalid(_))));

    assert_eq!(report_rows(&db), 1);
    assert_eq!(rec.inspect_run(run_a()).unwrap(), before);
    // The next accepted report still gets the next gapless sequence.
    assert_eq!(rec.append_report(&activity(run_a(), "ok2")).unwrap().sequence(), 2);
}

// ---------------------------------------------------------------------------
// Merged legacy + report view
// ---------------------------------------------------------------------------

fn seed_legacy_run(db: &Db, run_id: Uuid, events: usize) -> Uuid {
    let workflow_id = Uuid::new_v4();
    db.conn()
        .execute_batch(&format!(
            "INSERT INTO workflows VALUES ('{workflow_id}', 'legacy', 't', 't');
             INSERT INTO runs (run_id, workflow_id, workflow_version, status, workspace_root, created_at)
               VALUES ('{run_id}', '{workflow_id}', 1, 'succeeded', '/w', 't');"
        ))
        .unwrap();
    for i in 0..events {
        let ev = RunEvent {
            event_id: Uuid::new_v4(),
            run_id,
            workflow_id,
            node_id: None,
            event_type: format!("legacy.{i}"),
            timestamp: Utc::now(),
            payload: serde_json::json!({}),
            causation_id: None,
            correlation_id: None,
        };
        EventRepository::new(db).append_event(&ev).unwrap();
    }
    workflow_id
}

#[test]
fn merged_view_labels_legacy_and_orders_reports_after_it() {
    let db = Db::open_in_memory().unwrap();
    seed_legacy_run(&db, run_a(), 2);
    let rec = Recorder::new(&db);
    rec.append_report(&activity(run_a(), "n1")).unwrap();

    let all = rec.run_records(run_a(), RecordCursor::default(), 100).unwrap();
    let positions: Vec<RecordPosition> = all.iter().map(|r| r.position).collect();
    assert_eq!(
        positions,
        vec![RecordPosition::Legacy(1), RecordPosition::Legacy(2), RecordPosition::Report(1)]
    );
    assert_eq!(all[0].provenance, Provenance::Legacy);
    assert!(matches!(&all[1].item, RecordItem::Legacy { event } if event.event_type == "legacy.1"));
    assert_eq!(all[2].provenance, Provenance::Recorded { source: SourceTier::Hook });
}

#[test]
fn cursor_backfills_then_follows_without_gaps_or_duplicates() {
    let db = Db::open_in_memory().unwrap();
    seed_legacy_run(&db, run_a(), 3);
    let rec = Recorder::new(&db);
    for i in 0..3 {
        rec.append_report(&activity(run_a(), &format!("f{i}"))).unwrap();
    }

    let mut cursor = RecordCursor::default();
    let mut seen = Vec::new();
    loop {
        let page = rec.run_records(run_a(), cursor, 2).unwrap();
        if page.is_empty() {
            break;
        }
        for r in page {
            cursor.advance(r.position);
            seen.push(r.position);
        }
    }
    assert_eq!(seen.len(), 6);
    // Follow: a new report appears exactly once after the saved cursor.
    rec.append_report(&activity(run_a(), "f3")).unwrap();
    let next = rec.run_records(run_a(), cursor, 10).unwrap();
    assert_eq!(next.len(), 1);
    assert_eq!(next[0].position, RecordPosition::Report(4));
}

#[test]
fn task_cycle_query_returns_cycle_reports() {
    let db = Db::open_in_memory().unwrap();
    let rec = Recorder::new(&db);
    let mut r: ReportEnvelope = serde_json::from_str(include_str!(
        "../../../../schemas/examples/assistant-report/valid-worker-summary.json"
    ))
    .unwrap();
    let cycle = r.task_cycle.as_ref().unwrap().cycle_id;
    rec.append_report(&r).unwrap();
    r.report_id.push_str(":other-run");
    r.task_cycle = None;
    r.body = ReportBody::Coverage;
    rec.append_report(&r).unwrap();
    let got = rec.task_cycle_reports(cycle).unwrap();
    assert_eq!(got.len(), 1);
    assert!(matches!(got[0].body, ReportBody::WorkerSummary { .. }));
}

#[test]
fn run_owner_revision_and_mode_are_pinned_by_first_report() {
    let db = Db::open_in_memory().unwrap();
    let rec = Recorder::new(&db);
    rec.append_report(&activity(run_a(), "p1")).unwrap();

    let mut other_owner = activity(run_a(), "p2");
    other_owner.owner.session_id = "sess-other".into();
    let mut other_rev = activity(run_a(), "p3");
    other_rev.workflow_revision = 9;
    let mut other_harness = activity(run_a(), "p4");
    other_harness.owner.harness = Harness::Codex;
    for (bad, field) in [(other_owner, "owner"), (other_rev, "workflow_revision"), (other_harness, "owner")] {
        match rec.append_report(&bad) {
            Err(RecordError::RunContextConflict { field: f, .. }) => assert_eq!(f, field),
            other => panic!("expected context conflict, got {other:?}"),
        }
    }
    assert_eq!(report_rows(&db), 1);

    // A worker session under the same owner is accepted.
    let mut worker = activity(run_a(), "p5");
    worker.owner.worker_session_id = Some("sess-worker".into());
    assert_eq!(rec.append_report(&worker).unwrap().sequence(), 2);

    let ctx = rec.run_context(run_a()).unwrap().unwrap();
    assert_eq!(ctx.owner.session_id, "sess-7f3a");
    assert_eq!((ctx.report_count, ctx.last_report_sequence), (2, 2));
    assert_eq!(rec.latest_run_for_session("sess-7f3a").unwrap().unwrap().run_id, run_a());
    assert!(rec.latest_run_for_session("nobody").unwrap().is_none());
    assert_eq!(rec.list_runs().unwrap().len(), 1);
    assert_eq!(rec.report_sequence("p5").unwrap(), Some(2));
}

// ---------------------------------------------------------------------------
// Owner loss, coverage and control requests
// ---------------------------------------------------------------------------

#[test]
fn contact_lost_is_a_coverage_gap_not_an_outcome() {
    let db = Db::open_in_memory().unwrap();
    let rec = Recorder::new(&db);
    rec.append_report(&activity(run_a(), "act")).unwrap();
    let lost: ReportEnvelope = serde_json::from_str(CONTACT_LOST).unwrap();
    rec.append_report(&lost).unwrap();

    let view = rec.inspect_run(run_a()).unwrap();
    assert_eq!(view.report_count, 2);
    assert_eq!(
        view.contact_lost_since,
        Some(Utc.with_ymd_and_hms(2026, 12, 4, 21, 7, 30).unwrap())
    );
    // Earlier activity is still recorded and visible.
    assert_eq!(rec.run_records(run_a(), RecordCursor::default(), 10).unwrap().len(), 2);
    let session = view
        .coverage
        .iter()
        .find(|c| c.capability == CaptureCapability::SessionLifecycle)
        .unwrap();
    assert_eq!(session.status, CoverageStatus::Unknown);
    let tool = view.coverage.iter().find(|c| c.capability == CaptureCapability::ToolUse).unwrap();
    assert_eq!(tool.status, CoverageStatus::Captured);
    // No run status was written by the recorder.
    let runs: i64 = db.conn().query_row("SELECT COUNT(*) FROM runs", [], |r| r.get(0)).unwrap();
    assert_eq!(runs, 0);

    // Later owner activity clears the lost-contact marker.
    rec.append_report(&activity(run_a(), "act2")).unwrap();
    assert_eq!(rec.inspect_run(run_a()).unwrap().contact_lost_since, None);
}

#[test]
fn control_request_stays_pending_until_outcome() {
    let db = Db::open_in_memory().unwrap();
    let rec = Recorder::new(&db);
    let req: ControlRequest = serde_json::from_str(CANCEL_REQUEST).unwrap();
    assert_eq!(rec.create_control_request(&req).unwrap(), RequestAck::Created);
    assert_eq!(rec.create_control_request(&req).unwrap(), RequestAck::Duplicate);
    let mut changed = req.clone();
    changed.actor = "someone-else".into();
    assert!(matches!(rec.create_control_request(&changed), Err(RecordError::Conflict(_))));

    let view = rec.inspect_run(run_a()).unwrap();
    assert_eq!(view.pending_requests.len(), 1);
    assert_eq!(view.pending_requests[0].last_phase, None);

    let mut ack: ReportEnvelope = serde_json::from_str(CONTROL_OUTCOME).unwrap();
    ack.report_id = "ack".into();
    ack.body = ReportBody::Control {
        request_id: req.request_id,
        phase: ControlPhase::Acknowledged,
        outcome: None,
        detail: None,
    };
    rec.append_report(&ack).unwrap();
    let view = rec.inspect_run(run_a()).unwrap();
    assert_eq!(view.pending_requests[0].last_phase, Some(ControlPhase::Acknowledged));

    rec.append_report(&serde_json::from_str::<ReportEnvelope>(CONTROL_OUTCOME).unwrap()).unwrap();
    assert!(rec.inspect_run(run_a()).unwrap().pending_requests.is_empty());
}

#[test]
fn reopening_database_only_reads_recorded_state() {
    let path = temp_db_path("reopen");
    {
        let db = Db::open(&path).unwrap();
        let rec = Recorder::new(&db);
        rec.append_report(&activity(run_a(), "r1")).unwrap();
        rec.append_report(&serde_json::from_str::<ReportEnvelope>(CONTACT_LOST).unwrap()).unwrap();
        rec.create_control_request(&serde_json::from_str(CANCEL_REQUEST).unwrap()).unwrap();
    }
    let before_rows;
    {
        let db = Db::open(&path).unwrap();
        before_rows = report_rows(&db);
        let view = Recorder::new(&db).inspect_run(run_a()).unwrap();
        assert!(view.contact_lost_since.is_some());
        assert_eq!(view.pending_requests.len(), 1);
    }
    // Restart again: still nothing appended, nothing resolved on its own.
    let db = Db::open(&path).unwrap();
    assert_eq!(report_rows(&db), before_rows);
    assert_eq!(Recorder::new(&db).inspect_run(run_a()).unwrap().pending_requests.len(), 1);
    drop(db);
    remove_db(&path);
}

// ---------------------------------------------------------------------------
// Multi-process contention
// ---------------------------------------------------------------------------

const WRITERS: usize = 4;
const PER_WRITER: usize = 30;
const SHARED: usize = 5;
const PER_WRITER_B: usize = 10;
const ENV_DB: &str = "PIGEONCOOP_CONTENTION_DB";
const ENV_WRITER: &str = "PIGEONCOOP_CONTENTION_WRITER";

fn run_b() -> Uuid {
    "00000000-0000-4000-8000-00000000000b".parse().unwrap()
}

fn temp_db_path(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("pigeoncoop_{tag}_{}.sqlite", Uuid::new_v4()))
}

fn remove_db(path: &PathBuf) {
    for suffix in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
    }
}

/// Child-process body. A no-op unless spawned by the contention test.
#[test]
fn contention_writer_child() {
    let (Ok(path), Ok(writer)) = (std::env::var(ENV_DB), std::env::var(ENV_WRITER)) else {
        return;
    };
    let db = Db::open(&path).expect("child open");
    let rec = Recorder::new(&db);
    for i in 0..PER_WRITER {
        rec.append_report(&activity(run_a(), &format!("w{writer}:{i}"))).expect("append");
        // Every writer races to deliver the same shared reports.
        if i < SHARED {
            rec.append_report(&activity(run_a(), &format!("shared:{i}"))).expect("shared append");
        }
        if i < PER_WRITER_B {
            rec.append_report(&activity(run_b(), &format!("b:w{writer}:{i}"))).expect("append b");
        }
    }
}

#[test]
fn concurrent_writer_processes_get_unique_ids_and_gapless_sequences() {
    let path = temp_db_path("contention");
    let exe = std::env::current_exe().unwrap();
    let children: Vec<_> = (0..WRITERS)
        .map(|w| {
            Command::new(&exe)
                .args(["tests::recording::contention_writer_child", "--exact", "--test-threads=1", "--nocapture"])
                .env(ENV_DB, &path)
                .env(ENV_WRITER, w.to_string())
                .spawn()
                .expect("spawn writer")
        })
        .collect();
    for mut child in children {
        assert!(child.wait().unwrap().success(), "writer process failed");
    }

    let db = Db::open(&path).unwrap();
    let check = |run: Uuid, expected: usize| {
        let (count, distinct, min, max): (i64, i64, i64, i64) = db
            .conn()
            .query_row(
                "SELECT COUNT(*), COUNT(DISTINCT report_id), MIN(sequence), MAX(sequence) \
                 FROM reports WHERE run_id = ?1",
                [run.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(count as usize, expected, "row count for {run}");
        assert_eq!(distinct, count, "unique report identities");
        assert_eq!((min, max), (1, count), "gapless sequences 1..=n");
    };
    check(run_a(), WRITERS * PER_WRITER + SHARED);
    check(run_b(), WRITERS * PER_WRITER_B);
    drop(db);
    remove_db(&path);
}
