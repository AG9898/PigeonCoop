-- Migration 003: recorded retention prunes (FOUND-903, DEC-020).
--
-- Additive only. A prune deletes `reports` and `control_requests` rows of runs
-- whose newest record is older than the project retention cutoff. The prune
-- itself is recorded here so replay and inspection can show that a run's
-- records were removed by policy rather than never captured. Legacy desktop
-- `events`/`runs` rows are not touched by prune.

CREATE TABLE IF NOT EXISTS retention_prunes (
    prune_id          TEXT    PRIMARY KEY,
    executed_at       TEXT    NOT NULL,
    retention_days    INTEGER NOT NULL CHECK (retention_days >= 0),
    cutoff            TEXT    NOT NULL,
    reports_deleted   INTEGER NOT NULL CHECK (reports_deleted >= 0),
    requests_deleted  INTEGER NOT NULL CHECK (requests_deleted >= 0)
);

CREATE TABLE IF NOT EXISTS pruned_runs (
    run_id    TEXT NOT NULL,
    prune_id  TEXT NOT NULL REFERENCES retention_prunes(prune_id),
    PRIMARY KEY (run_id, prune_id)
);
