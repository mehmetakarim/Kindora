-- Kindora P1.C/P1.D SQLite şema v1 örneği (fixture).
-- Şema, crates/screen-time/src/store.rs içindeki v1 migration'ın birebir
-- kopyasıdır; tests/migration.rs bunu gerçek depo koduyla karşılaştırarak doğrular.
CREATE TABLE daily_usage (
    day TEXT PRIMARY KEY CHECK (length(day) = 10),
    active_ms INTEGER NOT NULL DEFAULT 0 CHECK (active_ms >= 0),
    idle_ms INTEGER NOT NULL DEFAULT 0 CHECK (idle_ms >= 0),
    locked_ms INTEGER NOT NULL DEFAULT 0 CHECK (locked_ms >= 0),
    suspended_ms INTEGER NOT NULL DEFAULT 0 CHECK (suspended_ms >= 0),
    unknown_ms INTEGER NOT NULL DEFAULT 0 CHECK (unknown_ms >= 0),
    clock_adjusted INTEGER NOT NULL DEFAULT 0 CHECK (clock_adjusted IN (0, 1)),
    updated_wall_ms INTEGER NOT NULL
);
CREATE TABLE usage_segments (
    id INTEGER PRIMARY KEY,
    run_id TEXT NOT NULL,
    day TEXT NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('ACTIVE','IDLE','SESSION_LOCKED','SUSPENDED','UNKNOWN')),
    start_wall_ms INTEGER NOT NULL,
    end_wall_ms INTEGER NOT NULL,
    duration_ms INTEGER NOT NULL CHECK (duration_ms >= 0)
);
CREATE INDEX usage_segments_day ON usage_segments(day);
CREATE TABLE policy_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    version INTEGER NOT NULL,
    source TEXT NOT NULL,
    policy_json TEXT NOT NULL,
    applied_wall_ms INTEGER NOT NULL
);
CREATE TABLE break_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    phase TEXT NOT NULL,
    active_since_break_ms INTEGER NOT NULL,
    due_elapsed_ms INTEGER NOT NULL,
    complete_elapsed_ms INTEGER NOT NULL,
    active_during_break_ms INTEGER NOT NULL,
    inactive_run_ms INTEGER NOT NULL,
    seq INTEGER NOT NULL,
    saved_wall_ms INTEGER NOT NULL
);
CREATE TABLE lifecycle_events (
    id INTEGER PRIMARY KEY,
    wall_ms INTEGER NOT NULL,
    run_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    detail TEXT NOT NULL DEFAULT ''
);


-- Sentetik, anonim kayıtlar: gerçek cihazdan alınmış kullanım verisi DEĞİLDİR.
INSERT INTO daily_usage (day, active_ms, idle_ms, locked_ms, suspended_ms, unknown_ms, clock_adjusted, updated_wall_ms) VALUES
    ('2026-10-28', 5400000, 1200000, 300000, 0, 86000, 0, 1793232000000),
    ('2026-10-29', 7200000, 2400000, 152000, 3600000, 41000, 0, 1793318400000),
    ('2026-10-30', 1830000, 610000, 0, 0, 1245000, 1, 1793404800000),
    ('2026-10-31', 362000, 0, 0, 0, 0, 0, 1793449200000);
INSERT INTO usage_segments (id, run_id, day, state, start_wall_ms, end_wall_ms, duration_ms) VALUES
    (1, 'a1001-1793232000000', '2026-10-28', 'ACTIVE', 1793232000000, 1793237400000, 5400000),
    (2, 'a1001-1793232000000', '2026-10-28', 'IDLE', 1793237400000, 1793238600000, 1200000),
    (3, 'a1001-1793232000000', '2026-10-28', 'SESSION_LOCKED', 1793238600000, 1793238900000, 300000),
    (4, 'a1002-1793318400000', '2026-10-29', 'ACTIVE', 1793318400000, 1793325600000, 7200000),
    (5, 'a1002-1793318400000', '2026-10-29', 'SUSPENDED', 1793325600000, 1793329200000, 3600000),
    (6, 'a1003-1793404800000', '2026-10-30', 'UNKNOWN', 1793404800000, 1793406045000, 1245000),
    (7, 'a1003-1793404800000', '2026-10-30', 'ACTIVE', 1793406045000, 1793407875000, 1830000),
    (8, 'a1004-1793449200000', '2026-10-31', 'ACTIVE', 1793449200000, 1793449562000, 362000);
INSERT INTO policy_state (id, version, source, policy_json, applied_wall_ms) VALUES
    (1, 2, 'DEV_FILE', '{"version":2,"daily_limit_secs":360,"break_interval_secs":180,"break_duration_secs":60,"first_warning_secs":60,"final_warning_secs":20,"idle_threshold_secs":60}', 1793232000000);
INSERT INTO break_state (id, phase, active_since_break_ms, due_elapsed_ms, complete_elapsed_ms, active_during_break_ms, inactive_run_ms, seq, saved_wall_ms) VALUES
    (1, 'FIRST_WARNING', 125000, 0, 0, 0, 4000, 7, 1793449562000);
INSERT INTO lifecycle_events (id, wall_ms, run_id, kind, detail) VALUES
    (1, 1793232000000, 'a1001-1793232000000', 'AGENT_START', 'run_id=a1001-1793232000000 persistent=true'),
    (2, 1793232000000, 'a1001-1793232000000', 'POLICY_APPLIED', 'status=Ok version=2'),
    (3, 1793238900000, 'a1001-1793232000000', 'AGENT_STOP', 'run_id=a1001-1793232000000'),
    (4, 1793318400000, 'a1002-1793318400000', 'REPORTER_ACQUIRED', 'kind=BACKGROUND_LOGON_TASK session=2 pid=4242 conn=1'),
    (5, 1793404800000, 'a1003-1793404800000', 'CLOCK_JUMP', 'skew_ms=120000'),
    (6, 1793406045000, 'a1003-1793404800000', 'REPORTER_RELEASED', 'reason=stale kind=BACKGROUND_LOGON_TASK session=2 pid=4242 conn=1'),
    (7, 1793449200000, 'a1004-1793449200000', 'USAGE_STATE', 'from=UNKNOWN to=ACTIVE');
PRAGMA user_version = 1;
