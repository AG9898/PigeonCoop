/// Tests for ingest-time redaction, transcript capture policy, retention prune
/// and redacted export (redaction.rs + recording.rs, FOUND-903).
///
/// Secrets are assembled at runtime so no token-shaped literal lives in the repo.
use chrono::{Duration, Utc};
use serde_json::json;
use uuid::Uuid;

use event_model::event::RunEvent;
use event_model::report::{
    CaptureCapability, ControlRequest, CoverageStatus, RedactionReason, ReportBody, ReportEnvelope,
    SourceTier,
};

use crate::recording::{AppendAck, RecordError, RecordItem, RecordPosition, Recorder};
use crate::redaction::{CapturePolicy, NamedRule, REDACTED};
use crate::repositories::EventRepository;
use crate::sqlite::Db;

const HOOK_ACTIVITY: &str =
    include_str!("../../../../schemas/examples/assistant-report/valid-hook-activity-redacted.json");
const CANCEL_REQUEST: &str =
    include_str!("../../../../schemas/examples/control-request/valid-cancel.json");

fn github_token() -> String {
    format!("ghp_{}", "a1B2".repeat(9))
}
fn aws_key() -> String {
    format!("AKIA{}", "QWERTYUIOP234567")
}
fn anthropic_key() -> String {
    format!("sk-ant-{}", "x9Y8z7W6".repeat(4))
}
fn jwt() -> String {
    format!("eyJ{0}.{0}.{0}", "hbGciOiJIUzI1Ni")
}
const ENV_SECRET: &str = "env-only-value-7f3a9c";
const USER_SECRET: &str = "INTERNAL-PROJ-778812";
const DOTENV_CONTENT: &str = "plain dotenv line that matches no pattern";
const ENV_CONTAINER_VALUE: &str = "container-held-value";

fn report(run_id: Uuid, report_id: &str, source: SourceTier, payload: serde_json::Value) -> ReportEnvelope {
    let mut r: ReportEnvelope = serde_json::from_str(HOOK_ACTIVITY).unwrap();
    r.run_id = run_id;
    r.report_id = report_id.to_owned();
    r.source = source;
    r.redactions.clear();
    r.body = ReportBody::Activity { event_type: "command.completed".into(), node_id: None, payload };
    r
}

fn recorder(db: &Db) -> Recorder<'_> {
    Recorder::new(db).with_env_values(vec![("MY_API_TOKEN".into(), ENV_SECRET.into())])
}

fn all_secrets() -> Vec<String> {
    vec![
        github_token(),
        aws_key(),
        anthropic_key(),
        jwt(),
        ENV_SECRET.into(),
        USER_SECRET.into(),
        DOTENV_CONTENT.into(),
        ENV_CONTAINER_VALUE.into(),
    ]
}

/// Every text column of every table, concatenated.
fn database_text(db: &Db) -> String {
    let mut out = String::new();
    for table in ["reports", "control_requests", "events", "settings", "retention_prunes", "pruned_runs"] {
        let mut stmt = db.conn().prepare(&format!("SELECT * FROM {table}")).unwrap();
        let cols = stmt.column_count();
        let mut rows = stmt.query([]).unwrap();
        while let Some(row) = rows.next().unwrap() {
            for i in 0..cols {
                if let Ok(s) = row.get::<_, String>(i) {
                    out.push_str(&s);
                    out.push('\n');
                }
            }
        }
    }
    out
}

fn seeded_policy(full_transcript: bool) -> CapturePolicy {
    CapturePolicy {
        full_transcript,
        retention_days: None,
        user_patterns: vec![NamedRule { id: "project.internal_id".into(), pattern: r"INTERNAL-PROJ-\d+".into() }],
        path_globs: vec![NamedRule { id: "project.dotenv".into(), pattern: "**/.env".into() }],
    }
}

/// Seed hook, transcript, command output and artifact reports carrying secrets.
fn seed_secret_reports(rec: &Recorder<'_>, run: Uuid) {
    let hook = report(
        run,
        "hook-1",
        SourceTier::Hook,
        json!({
            "tool": "Bash",
            "command": format!("curl -H 'Authorization: Bearer {}' https://api", anthropic_key()),
            "env": { "MY_API_TOKEN": ENV_CONTAINER_VALUE, "DEPTH": 3 }
        }),
    );
    let output = report(
        run,
        "cmd-1",
        SourceTier::Hook,
        json!({
            "command": "cargo test",
            "exit_code": 1,
            "stdout": format!("pushing with {} and {}", github_token(), ENV_SECRET),
            "stderr": format!("aws {} ticket {}", aws_key(), USER_SECRET)
        }),
    );
    let transcript = report(
        run,
        "transcript-1",
        SourceTier::Transcript,
        json!({ "role": "assistant", "text": format!("the jwt is {}", jwt()) }),
    );
    let artifact = report(
        run,
        "artifact-1",
        SourceTier::Artifact,
        json!({ "files": [
            { "path": "config/.env", "content": DOTENV_CONTENT },
            { "path": "src/main.rs", "content": format!("let k = \"{}\";", github_token()) }
        ]}),
    );
    for r in [hook, output, transcript, artifact] {
        assert!(matches!(rec.append_report(&r).unwrap(), AppendAck::Appended { .. }));
    }
}

#[test]
fn seeded_secrets_never_reach_database_or_export() {
    let db = Db::open_in_memory().unwrap();
    let rec = recorder(&db);
    rec.set_capture_policy(&seeded_policy(true)).unwrap();
    let run = Uuid::new_v4();
    seed_secret_reports(&rec, run);

    let stored = database_text(&db);
    let export = serde_json::to_string(&rec.export_run(run).unwrap()).unwrap();
    for secret in all_secrets() {
        assert!(!stored.contains(&secret), "secret reached database: {secret}");
        assert!(!export.contains(&secret), "secret reached export: {secret}");
    }
    // Non-secret context survives.
    assert!(stored.contains("cargo test") && stored.contains("config/.env") && stored.contains(REDACTED));
}

#[test]
fn each_redaction_is_a_typed_gap_in_replay_and_evidence_queries() {
    let db = Db::open_in_memory().unwrap();
    let rec = recorder(&db);
    rec.set_capture_policy(&seeded_policy(true)).unwrap();
    let run = Uuid::new_v4();
    seed_secret_reports(&rec, run);

    let gaps = rec.redaction_gaps(run).unwrap();
    let has = |seq: u64, path: &str, reason: RedactionReason, rule: &str| {
        gaps.iter().any(|g| {
            g.position == RecordPosition::Report(seq)
                && g.gap.field_path == path
                && g.gap.reason == reason
                && g.gap.rule_id.as_deref() == Some(rule)
                && g.gap.removed_bytes.unwrap_or(0) > 0
        })
    };
    assert!(has(1, "/body/payload/command", RedactionReason::SecretPattern, "builtin.sk_api_key"));
    assert!(has(1, "/body/payload/env/MY_API_TOKEN", RedactionReason::EnvironmentValue, "builtin.env_container"));
    assert!(has(1, "/body/payload/env/DEPTH", RedactionReason::EnvironmentValue, "builtin.env_container"));
    assert!(has(2, "/body/payload/stdout", RedactionReason::SecretPattern, "builtin.github_token"));
    assert!(has(2, "/body/payload/stdout", RedactionReason::EnvironmentValue, "env.MY_API_TOKEN"));
    assert!(has(2, "/body/payload/stderr", RedactionReason::SecretPattern, "builtin.aws_access_key"));
    assert!(has(2, "/body/payload/stderr", RedactionReason::UserPattern, "project.internal_id"));
    assert!(has(3, "/body/payload/text", RedactionReason::SecretPattern, "builtin.jwt"));
    assert!(has(4, "/body/payload/files/0/content", RedactionReason::PathGlob, "project.dotenv"));
    assert!(has(4, "/body/payload/files/1/content", RedactionReason::SecretPattern, "builtin.github_token"));

    // Gaps never carry the removed text.
    let gaps_json = serde_json::to_string(&gaps).unwrap();
    for secret in all_secrets() {
        assert!(!gaps_json.contains(&secret));
    }

    // Replay view and inspection surface the same gaps.
    let records = rec.run_records(run, Default::default(), 100).unwrap();
    let replay_gaps: usize = records
        .iter()
        .map(|r| match &r.item {
            RecordItem::Report { report, .. } => report.redactions.len(),
            RecordItem::Legacy { .. } => 0,
        })
        .sum();
    assert_eq!(replay_gaps, gaps.len());
    assert_eq!(rec.inspect_run(run).unwrap().redaction_count, gaps.len() as u64);
}

#[test]
fn redacted_retry_is_still_idempotent() {
    let db = Db::open_in_memory().unwrap();
    let rec = recorder(&db);
    let r = report(Uuid::new_v4(), "retry", SourceTier::Hook, json!({ "stdout": github_token() }));
    assert_eq!(rec.append_report(&r).unwrap(), AppendAck::Appended { sequence: 1 });
    assert_eq!(rec.append_report(&r).unwrap(), AppendAck::Duplicate { sequence: 1 });
}

#[test]
fn full_transcript_capture_is_off_unless_enabled() {
    let db = Db::open_in_memory().unwrap();
    let rec = recorder(&db);
    assert!(!rec.capture_policy().unwrap().full_transcript);
    let run = Uuid::new_v4();
    let text = "ordinary transcript sentence";
    rec.append_report(&report(run, "t-off", SourceTier::Transcript, json!({ "text": text }))).unwrap();
    // Non-transcript tiers keep their content.
    rec.append_report(&report(run, "h-off", SourceTier::Hook, json!({ "text": "hook text" }))).unwrap();

    let stored = rec.reports_after(run, 0, 10).unwrap();
    let ReportBody::Activity { payload, .. } = &stored[0].1.body else { panic!() };
    assert_eq!(payload, &json!({}));
    let cov = stored[0].1.coverage.iter().find(|c| c.capability == CaptureCapability::Transcript).unwrap();
    assert_eq!(cov.status, CoverageStatus::Partial);
    assert!(!database_text(&db).contains(text));
    assert!(database_text(&db).contains("hook text"));

    let mut policy = rec.capture_policy().unwrap();
    policy.full_transcript = true;
    rec.set_capture_policy(&policy).unwrap();
    rec.append_report(&report(run, "t-on", SourceTier::Transcript, json!({ "text": text }))).unwrap();
    assert!(database_text(&db).contains(text));
}

#[test]
fn invalid_policy_patterns_are_rejected() {
    let db = Db::open_in_memory().unwrap();
    let rec = Recorder::new(&db);
    let bad = CapturePolicy {
        user_patterns: vec![NamedRule { id: "broken".into(), pattern: "(".into() }],
        ..Default::default()
    };
    assert!(matches!(rec.set_capture_policy(&bad), Err(RecordError::Policy(_))));
    assert_eq!(rec.capture_policy().unwrap(), CapturePolicy::default());
}

// ---------------------------------------------------------------------------
// Retention prune
// ---------------------------------------------------------------------------

fn age_run(db: &Db, run: Uuid, days: i64) {
    let old = (Utc::now() - Duration::days(days)).to_rfc3339();
    db.conn()
        .execute("UPDATE reports SET received_at = ?1 WHERE run_id = ?2", rusqlite::params![old, run.to_string()])
        .unwrap();
    db.conn()
        .execute(
            "UPDATE control_requests SET created_at = ?1 WHERE run_id = ?2",
            rusqlite::params![old, run.to_string()],
        )
        .unwrap();
}

#[test]
fn prune_without_retention_policy_is_refused_and_records_nothing() {
    let db = Db::open_in_memory().unwrap();
    let rec = Recorder::new(&db);
    assert!(matches!(rec.prune(Utc::now()), Err(RecordError::NoRetentionPolicy)));
    assert!(rec.prune_history().unwrap().is_empty());
}

#[test]
fn prune_removes_only_expired_runs_and_is_recorded() {
    let db = Db::open_in_memory().unwrap();
    let rec = Recorder::new(&db);
    rec.set_capture_policy(&CapturePolicy { retention_days: Some(30), ..Default::default() }).unwrap();

    let mut request: ControlRequest = serde_json::from_str(CANCEL_REQUEST).unwrap();
    let old_run = request.run_id;
    let fresh_run = Uuid::new_v4();
    let mixed_run = Uuid::new_v4();
    rec.append_report(&report(old_run, "old-1", SourceTier::Hook, json!({}))).unwrap();
    rec.append_report(&report(old_run, "old-2", SourceTier::Hook, json!({}))).unwrap();
    rec.create_control_request(&request).unwrap();
    rec.append_report(&report(fresh_run, "fresh-1", SourceTier::Hook, json!({}))).unwrap();
    rec.append_report(&report(mixed_run, "mixed-1", SourceTier::Hook, json!({}))).unwrap();
    age_run(&db, old_run, 40);
    age_run(&db, mixed_run, 40);
    // A newer record keeps the whole mixed run.
    request.request_id = Uuid::new_v4();
    request.run_id = mixed_run;
    rec.create_control_request(&request).unwrap();
    db.conn()
        .execute(
            "UPDATE control_requests SET created_at = ?1 WHERE request_id = ?2",
            rusqlite::params![Utc::now().to_rfc3339(), request.request_id.to_string()],
        )
        .unwrap();

    let prune = rec.prune(Utc::now()).unwrap();
    assert_eq!(prune.run_ids, vec![old_run]);
    assert_eq!((prune.reports_deleted, prune.requests_deleted), (2, 1));
    assert_eq!(prune.retention_days, 30);

    assert!(rec.reports_after(old_run, 0, 10).unwrap().is_empty());
    assert_eq!(rec.reports_after(fresh_run, 0, 10).unwrap().len(), 1);
    assert_eq!(rec.reports_after(mixed_run, 0, 10).unwrap().len(), 1);
    assert_eq!(rec.inspect_run(mixed_run).unwrap().pending_requests.len(), 1);

    // The prune itself is recorded and visible to inspection and export.
    assert_eq!(rec.prune_history().unwrap(), vec![prune.clone()]);
    assert_eq!(rec.inspect_run(old_run).unwrap().pruned_by, vec![prune.prune_id]);
    assert!(rec.inspect_run(fresh_run).unwrap().pruned_by.is_empty());
    assert_eq!(rec.export_run(old_run).unwrap().pruned_by, vec![prune.prune_id]);

    // A second prune with nothing expired is still recorded.
    let second = rec.prune(Utc::now()).unwrap();
    assert!(second.run_ids.is_empty());
    assert_eq!(rec.prune_history().unwrap().len(), 2);
}

#[test]
fn export_redacts_legacy_events() {
    let db = Db::open_in_memory().unwrap();
    let rec = recorder(&db);
    let run = Uuid::new_v4();
    let workflow_id = Uuid::new_v4();
    db.conn()
        .execute_batch(&format!(
            "INSERT INTO workflows VALUES ('{workflow_id}', 'legacy', 't', 't');
             INSERT INTO runs (run_id, workflow_id, workflow_version, status, workspace_root, created_at)
               VALUES ('{run}', '{workflow_id}', 1, 'succeeded', '/w', 't');"
        ))
        .unwrap();
    EventRepository::new(&db)
        .append_event(&RunEvent {
            event_id: Uuid::new_v4(),
            run_id: run,
            workflow_id,
            node_id: None,
            event_type: "command.completed".into(),
            timestamp: Utc::now(),
            payload: json!({ "stdout": format!("token {}", github_token()) }),
            causation_id: None,
            correlation_id: None,
        })
        .unwrap();

    let export = rec.export_run(run).unwrap();
    assert!(!serde_json::to_string(&export).unwrap().contains(&github_token()));
    assert_eq!(export.legacy_redactions.len(), 1);
    assert_eq!(export.legacy_redactions[0].position, RecordPosition::Legacy(1));
    assert_eq!(export.legacy_redactions[0].gap.field_path, "/payload/stdout");
}
