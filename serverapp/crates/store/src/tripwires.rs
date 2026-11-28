use chrono::{DateTime, Utc};
use domain::{Case, CaseStatus, Outcome, RiskLevel, Tripwire, TripwireAlert, TripwireEventType};
use uuid::Uuid;

use crate::{envelope, parse_or, Result, Store};

#[derive(sqlx::FromRow)]
struct TripwireRow {
    id: Uuid,
    node_id: i32,
    name: String,
    lat: f64,
    lon: f64,
    active: bool,
    last_alert_at: Option<DateTime<Utc>>,
    battery_pct: Option<i16>,
}

impl From<TripwireRow> for Tripwire {
    fn from(r: TripwireRow) -> Self {
        Tripwire {
            id: r.id,
            node_id: r.node_id,
            name: r.name,
            lat: r.lat,
            lon: r.lon,
            active: r.active,
            last_alert_at: r.last_alert_at,
            battery_pct: r.battery_pct,
        }
    }
}

const TRIPWIRE_SELECT: &str = "SELECT t.id, t.node_id, t.name, t.lat, t.lon, t.active, a.event_ts AS last_alert_at, a.battery_pct
     FROM tripwires t
     LEFT JOIN LATERAL (SELECT event_ts, battery_pct FROM tripwire_alerts WHERE node_id = t.node_id ORDER BY event_ts DESC LIMIT 1) a ON true";

#[derive(sqlx::FromRow)]
struct AlertRow {
    id: Uuid,
    tripwire_id: Option<Uuid>,
    node_id: i32,
    event_type: String,
    event_ts: DateTime<Utc>,
    received_at: DateTime<Utc>,
    peak_sound: i32,
    duration_s: i32,
    light: i32,
    tamper: bool,
    temperature_c: f32,
    battery_pct: i16,
    seq: i32,
    lat: Option<f64>,
    lon: Option<f64>,
    case_id: Option<Uuid>,
}

impl From<AlertRow> for TripwireAlert {
    fn from(r: AlertRow) -> Self {
        TripwireAlert {
            id: r.id,
            tripwire_id: r.tripwire_id,
            node_id: r.node_id,
            event_type: parse_or(&r.event_type, TripwireEventType::Unknown),
            event_ts: r.event_ts,
            received_at: r.received_at,
            peak_sound: r.peak_sound,
            duration_s: r.duration_s,
            light: r.light,
            tamper: r.tamper,
            temperature_c: r.temperature_c,
            battery_pct: r.battery_pct,
            seq: r.seq,
            lat: r.lat,
            lon: r.lon,
            case_id: r.case_id,
        }
    }
}

const ALERT_SELECT: &str = "SELECT a.id, a.tripwire_id, a.node_id, a.event_type, a.event_ts, a.received_at, a.peak_sound, a.duration_s,
            a.light, a.tamper, a.temperature_c, a.battery_pct, a.seq, t.lat, t.lon, a.case_id
     FROM tripwire_alerts a LEFT JOIN tripwires t ON t.id = a.tripwire_id";

#[derive(sqlx::FromRow)]
struct CaseRow {
    id: Uuid,
    status: String,
    risk_level: String,
    lat: f64,
    lon: f64,
    summary: String,
    opened_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    assigned_to: Option<Uuid>,
    outcome: Option<String>,
    event_ids: Vec<Uuid>,
    alert_ids: Vec<Uuid>,
}

impl From<CaseRow> for Case {
    fn from(r: CaseRow) -> Self {
        Case {
            id: r.id,
            status: parse_or(&r.status, CaseStatus::Open),
            risk_level: parse_or(&r.risk_level, RiskLevel::Medium),
            lat: r.lat,
            lon: r.lon,
            summary: r.summary,
            opened_at: r.opened_at,
            updated_at: r.updated_at,
            assigned_to: r.assigned_to,
            outcome: r.outcome.and_then(|o| o.parse().ok()),
            event_ids: r.event_ids,
            alert_ids: r.alert_ids,
        }
    }
}

const CASE_COLS: &str = "id, status, risk_level, lat, lon, summary, opened_at, updated_at, assigned_to, outcome, event_ids, alert_ids";

pub struct NewAlert {
    pub node_id: i32,
    pub event_type: TripwireEventType,
    pub event_ts: DateTime<Utc>,
    pub peak_sound: i32,
    pub duration_s: i32,
    pub light: i32,
    pub tamper: bool,
    pub temperature_c: f32,
    pub battery_pct: i16,
    pub seq: i32,
    pub raw: Vec<u8>,
}

impl Store {
    pub async fn tripwires(&self) -> Result<Vec<Tripwire>> {
        let rows: Vec<TripwireRow> = sqlx::query_as(&format!("{TRIPWIRE_SELECT} ORDER BY t.node_id")).fetch_all(&self.pool).await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    pub async fn set_tripwire_active(&self, node_id: i32, active: bool) -> Result<()> {
        sqlx::query("UPDATE tripwires SET active = $2 WHERE node_id = $1").bind(node_id).bind(active).execute(&self.pool).await?;
        Ok(())
    }

    pub async fn upsert_tripwire(&self, node_id: i32, name: &str, lat: f64, lon: f64, active: bool) -> Result<Tripwire> {
        sqlx::query(
            "INSERT INTO tripwires (id, node_id, name, lat, lon, active) VALUES ($1, $2, $3, $4, $5, $6)
             ON CONFLICT (node_id) DO UPDATE SET name = EXCLUDED.name, lat = EXCLUDED.lat, lon = EXCLUDED.lon, active = EXCLUDED.active",
        )
        .bind(Uuid::new_v4())
        .bind(node_id)
        .bind(name)
        .bind(lat)
        .bind(lon)
        .bind(active)
        .execute(&self.pool)
        .await?;
        let r: TripwireRow = sqlx::query_as(&format!("{TRIPWIRE_SELECT} WHERE t.node_id = $1")).bind(node_id).fetch_one(&self.pool).await?;
        Ok(r.into())
    }

    /// Insert a decoded alert; `None` if it's a duplicate delivery.
    pub async fn insert_alert(&self, a: &NewAlert) -> Result<Option<TripwireAlert>> {
        let id = Uuid::new_v4();
        let r = sqlx::query(
            "INSERT INTO tripwire_alerts (id, tripwire_id, node_id, event_type, event_ts, peak_sound, duration_s, light, tamper, temperature_c, battery_pct, seq, raw)
             VALUES ($1, (SELECT id FROM tripwires WHERE node_id = $2), $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
             ON CONFLICT (node_id, seq, event_ts) DO NOTHING",
        )
        .bind(id)
        .bind(a.node_id)
        .bind(a.event_type.as_str())
        .bind(a.event_ts)
        .bind(a.peak_sound)
        .bind(a.duration_s)
        .bind(a.light)
        .bind(a.tamper)
        .bind(a.temperature_c)
        .bind(a.battery_pct)
        .bind(a.seq)
        .bind(&a.raw)
        .execute(&self.pool)
        .await?;
        if r.rows_affected() == 0 {
            return Ok(None);
        }
        self.alert(id).await
    }

    pub async fn alert(&self, id: Uuid) -> Result<Option<TripwireAlert>> {
        let r: Option<AlertRow> = sqlx::query_as(&format!("{ALERT_SELECT} WHERE a.id = $1")).bind(id).fetch_optional(&self.pool).await?;
        Ok(r.map(Into::into))
    }

    pub async fn alerts(&self, since: Option<DateTime<Utc>>, limit: i64) -> Result<Vec<TripwireAlert>> {
        let rows: Vec<AlertRow> =
            sqlx::query_as(&format!("{ALERT_SELECT} WHERE ($1::timestamptz IS NULL OR a.event_ts >= $1) ORDER BY a.event_ts DESC LIMIT $2"))
                .bind(since)
                .bind(limit.clamp(1, 2000))
                .fetch_all(&self.pool)
                .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// Engine alerts from tripwires within `radius_m` of a point in a time window.
    pub async fn engine_alerts_near(&self, lat: f64, lon: f64, radius_m: f64, from: DateTime<Utc>, to: DateTime<Utc>) -> Result<Vec<TripwireAlert>> {
        let env = envelope(lat, lon, radius_m);
        let rows: Vec<AlertRow> = sqlx::query_as(&format!(
            "{ALERT_SELECT}
             WHERE a.event_type = 'engine' AND a.event_ts BETWEEN $3 AND $4
               AND t.lat BETWEEN $7 AND $9 AND t.lon BETWEEN $6 AND $8
               AND ST_DWithin(ST_SetSRID(ST_MakePoint(t.lon, t.lat), 4326)::geography,
                              ST_SetSRID(ST_MakePoint($2, $1), 4326)::geography, $5)"
        ))
        .bind(lat)
        .bind(lon)
        .bind(from)
        .bind(to)
        .bind(radius_m)
        .bind(env.min_lon)
        .bind(env.min_lat)
        .bind(env.max_lon)
        .bind(env.max_lat)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    // ───────────── cases ─────────────

    pub async fn case(&self, id: Uuid) -> Result<Option<Case>> {
        let r: Option<CaseRow> = sqlx::query_as(&format!("SELECT {CASE_COLS} FROM cases WHERE id = $1")).bind(id).fetch_optional(&self.pool).await?;
        Ok(r.map(Into::into))
    }

    pub async fn cases(&self, status: Option<CaseStatus>, limit: i64) -> Result<Vec<Case>> {
        let rows: Vec<CaseRow> =
            sqlx::query_as(&format!("SELECT {CASE_COLS} FROM cases WHERE ($1::text IS NULL OR status = $1) ORDER BY updated_at DESC LIMIT $2"))
                .bind(status.map(|s| s.as_str()))
                .bind(limit.clamp(1, 1000))
                .fetch_all(&self.pool)
                .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// An open case near a point updated recently, to merge evidence into.
    pub async fn open_case_near(&self, lat: f64, lon: f64, radius_m: f64, since: DateTime<Utc>) -> Result<Option<Case>> {
        let r: Option<CaseRow> = sqlx::query_as(&format!(
            "SELECT {CASE_COLS} FROM cases
             WHERE status <> 'closed' AND updated_at >= $4
               AND ST_DWithin(ST_SetSRID(ST_MakePoint(lon, lat), 4326)::geography, ST_SetSRID(ST_MakePoint($2, $1), 4326)::geography, $3)
             ORDER BY updated_at DESC LIMIT 1"
        ))
        .bind(lat)
        .bind(lon)
        .bind(radius_m)
        .bind(since)
        .fetch_optional(&self.pool)
        .await?;
        Ok(r.map(Into::into))
    }

    pub async fn create_case(&self, lat: f64, lon: f64, risk: RiskLevel, summary: &str, event_ids: &[Uuid], alert_ids: &[Uuid]) -> Result<Case> {
        let r: CaseRow = sqlx::query_as(&format!(
            "INSERT INTO cases (id, status, risk_level, lat, lon, summary, event_ids, alert_ids)
             VALUES ($1, 'open', $2, $3, $4, $5, $6, $7) RETURNING {CASE_COLS}"
        ))
        .bind(Uuid::new_v4())
        .bind(risk.as_str())
        .bind(lat)
        .bind(lon)
        .bind(summary)
        .bind(event_ids)
        .bind(alert_ids)
        .fetch_one(&self.pool)
        .await?;
        sqlx::query("UPDATE tripwire_alerts SET case_id = $1 WHERE id = ANY($2)").bind(r.id).bind(alert_ids).execute(&self.pool).await?;
        Ok(r.into())
    }

    /// Add evidence to a case and raise (never lower) its risk.
    pub async fn extend_case(&self, id: Uuid, risk: RiskLevel, summary: Option<&str>, event_ids: &[Uuid], alert_ids: &[Uuid]) -> Result<Option<Case>> {
        let r: Option<CaseRow> = sqlx::query_as(&format!(
            "UPDATE cases SET
               event_ids = ARRAY(SELECT DISTINCT unnest(event_ids || $3::uuid[])),
               alert_ids = ARRAY(SELECT DISTINCT unnest(alert_ids || $4::uuid[])),
               risk_level = CASE WHEN array_position(ARRAY['low','medium','high','critical'], $2) >
                                      array_position(ARRAY['low','medium','high','critical'], risk_level)
                                 THEN $2 ELSE risk_level END,
               summary = COALESCE($5, summary),
               updated_at = now()
             WHERE id = $1 RETURNING {CASE_COLS}"
        ))
        .bind(id)
        .bind(risk.as_str())
        .bind(event_ids)
        .bind(alert_ids)
        .bind(summary)
        .fetch_optional(&self.pool)
        .await?;
        sqlx::query("UPDATE tripwire_alerts SET case_id = $1 WHERE id = ANY($2)").bind(id).bind(alert_ids).execute(&self.pool).await?;
        Ok(r.map(Into::into))
    }

    pub async fn update_case(&self, id: Uuid, status: Option<CaseStatus>, assigned_to: Option<Option<Uuid>>) -> Result<Option<Case>> {
        let r: Option<CaseRow> = sqlx::query_as(&format!(
            "UPDATE cases SET status = COALESCE($2, status),
                              assigned_to = CASE WHEN $3 THEN $4 ELSE assigned_to END,
                              updated_at = now()
             WHERE id = $1 RETURNING {CASE_COLS}"
        ))
        .bind(id)
        .bind(status.map(|s| s.as_str()))
        .bind(assigned_to.is_some())
        .bind(assigned_to.flatten())
        .fetch_optional(&self.pool)
        .await?;
        Ok(r.map(Into::into))
    }

    pub async fn case_outcome(&self, id: Uuid, outcome: Outcome, note: Option<&str>, by: Uuid) -> Result<Option<Case>> {
        let r: Option<CaseRow> = sqlx::query_as(&format!(
            "UPDATE cases SET outcome = $2, outcome_note = $3, outcome_by = $4, outcome_at = now(), status = 'closed', updated_at = now()
             WHERE id = $1 RETURNING {CASE_COLS}"
        ))
        .bind(id)
        .bind(outcome.as_str())
        .bind(note)
        .bind(by)
        .fetch_optional(&self.pool)
        .await?;
        Ok(r.map(Into::into))
    }
}
