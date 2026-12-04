-- Migration 002: versioned assistant report records (EVENT-900, DEC-017, DEC-018).
--
-- Additive only. Legacy `events` rows are not altered or backfilled: they carry no
-- source tier, owner or coverage and are projected as provenance `legacy`.
-- New records store the validated envelope JSON (schemas/assistant-report.v1.schema.json)
-- plus indexed key columns. The append transaction (FOUND-900) assigns `sequence`
-- per run and relies on the report_id primary key for idempotency: an identical
-- retry is acknowledged without a new row; different content under the same
-- report_id is rejected.

CREATE TABLE IF NOT EXISTS reports (
    report_id        TEXT    PRIMARY KEY,
    run_id           TEXT    NOT NULL,
    sequence         INTEGER NOT NULL CHECK (sequence >= 1),
    schema_version   INTEGER NOT NULL,
    source_tier      TEXT    NOT NULL
        CHECK (source_tier IN ('hook', 'transcript', 'artifact', 'assistant_report')),
    mode             TEXT    NOT NULL CHECK (mode IN ('real', 'simulation')),
    body_kind        TEXT    NOT NULL,
    owner_session_id TEXT    NOT NULL,
    task_cycle_id    TEXT,
    envelope_json    TEXT    NOT NULL,
    received_at      TEXT    NOT NULL,
    UNIQUE (run_id, sequence),
    -- Simulation output is an assertion only (never captured evidence).
    CHECK (mode = 'real' OR source_tier = 'assistant_report')
);

CREATE INDEX IF NOT EXISTS reports_task_cycle ON reports(task_cycle_id);

-- Pending/visible control requests addressed to an owner session. Requests have
-- an origin, not a source tier; delivery/ack/outcome are `control` reports.
CREATE TABLE IF NOT EXISTS control_requests (
    request_id       TEXT PRIMARY KEY,
    run_id           TEXT NOT NULL,
    owner_session_id TEXT NOT NULL,
    action           TEXT NOT NULL
        CHECK (action IN ('approve', 'reject', 'cancel', 'pause', 'resume')),
    origin           TEXT NOT NULL CHECK (origin IN ('cli', 'mcp', 'desktop', 'terminal')),
    schema_version   INTEGER NOT NULL,
    request_json     TEXT NOT NULL,
    created_at       TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS control_requests_owner ON control_requests(owner_session_id);
