-- Carpathum Grid initial schema.
CREATE EXTENSION IF NOT EXISTS postgis;
CREATE EXTENSION IF NOT EXISTS pg_trgm;

-- ───────────── tenants & auth ─────────────
CREATE TABLE orgs (
    id          uuid PRIMARY KEY,
    name        text NOT NULL,
    kind        text NOT NULL CHECK (kind IN ('commercial', 'public')),
    created_at  timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE users (
    id             uuid PRIMARY KEY,
    org_id         uuid NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
    email          text NOT NULL UNIQUE,
    name           text,
    password_hash  text NOT NULL,
    role           text NOT NULL CHECK (role IN ('viewer', 'analyst', 'admin', 'superadmin')),
    active         boolean NOT NULL DEFAULT true,
    created_at     timestamptz NOT NULL DEFAULT now(),
    last_login_at  timestamptz
);
CREATE INDEX users_org ON users (org_id);

CREATE TABLE refresh_tokens (
    id          uuid PRIMARY KEY,
    user_id     uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    token_hash  bytea NOT NULL UNIQUE,
    expires_at  timestamptz NOT NULL,
    revoked_at  timestamptz,
    created_at  timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE api_keys (
    id            uuid PRIMARY KEY,
    org_id        uuid NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
    name          text NOT NULL,
    prefix        text NOT NULL,
    key_hash      bytea NOT NULL UNIQUE,
    role          text NOT NULL DEFAULT 'analyst' CHECK (role IN ('viewer', 'analyst', 'admin')),
    created_by    uuid REFERENCES users(id) ON DELETE SET NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    last_used_at  timestamptz,
    revoked_at    timestamptz
);

CREATE TABLE audit_log (
    id          bigserial PRIMARY KEY,
    ts          timestamptz NOT NULL DEFAULT now(),
    org_id      uuid,
    user_id     uuid,
    api_key_id  uuid,
    action      text NOT NULL,
    target      text,
    details     jsonb
);
CREATE INDEX audit_log_org_ts ON audit_log (org_id, ts DESC);

-- ───────────── vessels & AIS ─────────────
CREATE TABLE vessels (
    mmsi         bigint PRIMARY KEY,
    imo          bigint,
    name         text,
    callsign     text,
    ship_type    smallint,
    destination  text,
    first_seen   timestamptz NOT NULL,
    last_seen    timestamptz NOT NULL
);
CREATE INDEX vessels_name_trgm ON vessels USING gin (name gin_trgm_ops);
CREATE INDEX vessels_imo ON vessels (imo) WHERE imo IS NOT NULL;

-- Raw positions, one partition per UTC day (created by the server).
CREATE TABLE ais_positions (
    mmsi        bigint NOT NULL,
    ts          timestamptz NOT NULL,
    lat         double precision NOT NULL,
    lon         double precision NOT NULL,
    sog         real,
    cog         real,
    heading     real,
    nav_status  smallint,
    source      smallint NOT NULL DEFAULT 0,
    geom        geometry(Point, 4326) GENERATED ALWAYS AS (ST_SetSRID(ST_MakePoint(lon, lat), 4326)) STORED
) PARTITION BY RANGE (ts);
CREATE INDEX ais_positions_mmsi_ts ON ais_positions (mmsi, ts);
CREATE INDEX ais_positions_geom ON ais_positions USING gist (geom);

-- Downsampled long-term track (one point per ship per bucket).
CREATE TABLE ais_positions_ds (
    mmsi  bigint NOT NULL,
    ts    timestamptz NOT NULL,
    lat   double precision NOT NULL,
    lon   double precision NOT NULL,
    sog   real,
    cog   real,
    PRIMARY KEY (mmsi, ts)
);

-- ───────────── anomalies ─────────────
CREATE TABLE vessel_events (
    id              uuid PRIMARY KEY,
    mmsi            bigint,
    kind            text NOT NULL CHECK (kind IN ('gap', 'jump', 'freeze', 'radar_dark', 'radar_mismatch')),
    class           text NOT NULL CHECK (class IN ('pending', 'jammed', 'suspicious', 'inconclusive')),
    started_at      timestamptz NOT NULL,
    ended_at        timestamptz,
    lat             double precision NOT NULL,
    lon             double precision NOT NULL,
    geom            geometry(Point, 4326) GENERATED ALWAYS AS (ST_SetSRID(ST_MakePoint(lon, lat), 4326)) STORED,
    details         jsonb NOT NULL DEFAULT '{}',
    neighbours      jsonb,
    radar_check_id  uuid,
    reason          text NOT NULL DEFAULT '',
    created_at      timestamptz NOT NULL DEFAULT now(),
    classified_at   timestamptz
);
CREATE INDEX vessel_events_mmsi_ts ON vessel_events (mmsi, started_at);
CREATE INDEX vessel_events_ts ON vessel_events (started_at);
CREATE INDEX vessel_events_geom ON vessel_events USING gist (geom);
CREATE INDEX vessel_events_pending ON vessel_events (started_at) WHERE class = 'pending';
-- one open gap per ship
CREATE UNIQUE INDEX vessel_events_open_gap ON vessel_events (mmsi) WHERE kind = 'gap' AND ended_at IS NULL;

-- ───────────── radar ─────────────
CREATE TABLE radar_checks (
    id           uuid PRIMARY KEY,
    status       text NOT NULL CHECK (status IN ('pending', 'done', 'no_pass', 'failed')),
    min_lon      double precision NOT NULL,
    min_lat      double precision NOT NULL,
    max_lon      double precision NOT NULL,
    max_lat      double precision NOT NULL,
    bbox         geometry(Polygon, 4326) GENERATED ALWAYS AS (ST_MakeEnvelope(min_lon, min_lat, max_lon, max_lat, 4326)) STORED,
    window_from  timestamptz NOT NULL,
    window_to    timestamptz NOT NULL,
    acquired_at  timestamptz,
    scene_id     text,
    source       text NOT NULL,
    reason       text NOT NULL,
    error        text,
    created_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX radar_checks_bbox ON radar_checks USING gist (bbox);

CREATE TABLE radar_detections (
    id                uuid PRIMARY KEY,
    check_id          uuid NOT NULL REFERENCES radar_checks(id) ON DELETE CASCADE,
    acquired_at       timestamptz NOT NULL,
    lat               double precision NOT NULL,
    lon               double precision NOT NULL,
    geom              geometry(Point, 4326) GENERATED ALWAYS AS (ST_SetSRID(ST_MakePoint(lon, lat), 4326)) STORED,
    peak_db           real NOT NULL,
    pixels            integer NOT NULL,
    matched_mmsi      bigint,
    match_distance_m  real
);
CREATE INDEX radar_detections_check ON radar_detections (check_id);
CREATE INDEX radar_detections_geom ON radar_detections USING gist (geom);
CREATE INDEX radar_detections_ts ON radar_detections (acquired_at);

-- ───────────── interference ─────────────
CREATE TABLE gpsjam_cells (
    day      date NOT NULL,
    h3       bigint NOT NULL,
    good     integer NOT NULL,
    bad      integer NOT NULL,
    pct_bad  real NOT NULL,
    lat      double precision NOT NULL,
    lon      double precision NOT NULL,
    PRIMARY KEY (day, h3)
);

-- ───────────── Kinéis tripwires & cases ─────────────
CREATE TABLE tripwires (
    id          uuid PRIMARY KEY,
    node_id     integer NOT NULL UNIQUE,
    name        text NOT NULL,
    lat         double precision NOT NULL,
    lon         double precision NOT NULL,
    active      boolean NOT NULL DEFAULT true,
    created_at  timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE cases (
    id            uuid PRIMARY KEY,
    status        text NOT NULL CHECK (status IN ('open', 'assigned', 'closed')),
    risk_level    text NOT NULL CHECK (risk_level IN ('low', 'medium', 'high', 'critical')),
    lat           double precision NOT NULL,
    lon           double precision NOT NULL,
    summary       text NOT NULL,
    event_ids     uuid[] NOT NULL DEFAULT '{}',
    alert_ids     uuid[] NOT NULL DEFAULT '{}',
    assigned_to   uuid REFERENCES users(id) ON DELETE SET NULL,
    outcome       text CHECK (outcome IN ('clear', 'violation')),
    outcome_note  text,
    outcome_by    uuid REFERENCES users(id) ON DELETE SET NULL,
    outcome_at    timestamptz,
    opened_at     timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX cases_status ON cases (status, updated_at DESC);

CREATE TABLE tripwire_alerts (
    id             uuid PRIMARY KEY,
    tripwire_id    uuid REFERENCES tripwires(id) ON DELETE SET NULL,
    node_id        integer NOT NULL,
    event_type     text NOT NULL,
    event_ts       timestamptz NOT NULL,
    received_at    timestamptz NOT NULL DEFAULT now(),
    peak_sound     integer NOT NULL,
    duration_s     integer NOT NULL,
    light          integer NOT NULL,
    tamper         boolean NOT NULL,
    temperature_c  real NOT NULL,
    battery_pct    smallint NOT NULL,
    seq            integer NOT NULL,
    raw            bytea NOT NULL,
    case_id        uuid REFERENCES cases(id) ON DELETE SET NULL,
    UNIQUE (node_id, seq, event_ts)
);
CREATE INDEX tripwire_alerts_ts ON tripwire_alerts (event_ts DESC);

-- ───────────── reports & tuning ─────────────
CREATE TABLE reports (
    id            uuid PRIMARY KEY,
    org_id        uuid NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
    created_by    uuid REFERENCES users(id) ON DELETE SET NULL,
    mmsi          bigint NOT NULL,
    from_ts       timestamptz NOT NULL,
    to_ts         timestamptz NOT NULL,
    status        text NOT NULL CHECK (status IN ('pending', 'ready', 'failed')),
    verdict       text CHECK (verdict IN ('normal', 'jammed', 'dark', 'suspicious')),
    risk_score    integer,
    risk_level    text CHECK (risk_level IN ('low', 'medium', 'high', 'critical')),
    explanation   jsonb NOT NULL DEFAULT '[]',
    evidence      jsonb,
    error         text,
    outcome       text CHECK (outcome IN ('clear', 'violation')),
    outcome_note  text,
    outcome_by    uuid REFERENCES users(id) ON DELETE SET NULL,
    outcome_at    timestamptz,
    created_at    timestamptz NOT NULL DEFAULT now(),
    completed_at  timestamptz
);
CREATE INDEX reports_org_ts ON reports (org_id, created_at DESC);
CREATE INDEX reports_mmsi ON reports (mmsi);

CREATE TABLE engine_rules (
    id          integer PRIMARY KEY DEFAULT 1 CHECK (id = 1),
    rules       jsonb NOT NULL,
    updated_at  timestamptz NOT NULL DEFAULT now(),
    updated_by  uuid REFERENCES users(id) ON DELETE SET NULL
);
