use chrono::{DateTime, Utc};
use domain::{BBox, EventClass, EventKind, Hotspot, Mmsi, NeighbourStats, VesselEvent, VesselHistory};
use sqlx::types::Json;
use uuid::Uuid;

use crate::{envelope, parse_or, Result, Store};

#[derive(sqlx::FromRow)]
struct EventRow {
    id: Uuid,
    mmsi: Option<i64>,
    kind: String,
    class: String,
    started_at: DateTime<Utc>,
    ended_at: Option<DateTime<Utc>>,
    lat: f64,
    lon: f64,
    details: serde_json::Value,
    neighbours: Option<Json<NeighbourStats>>,
    radar_check_id: Option<Uuid>,
    reason: String,
}

impl From<EventRow> for VesselEvent {
    fn from(r: EventRow) -> Self {
        VesselEvent {
            id: r.id,
            mmsi: r.mmsi,
            kind: parse_or(&r.kind, EventKind::Gap),
            class: parse_or(&r.class, EventClass::Inconclusive),
            started_at: r.started_at,
            ended_at: r.ended_at,
            lat: r.lat,
            lon: r.lon,
            details: r.details,
            neighbours: r.neighbours.map(|j| j.0),
            radar_check_id: r.radar_check_id,
            reason: r.reason,
        }
    }
}

const COLS: &str = "id, mmsi, kind, class, started_at, ended_at, lat, lon, details, neighbours, radar_check_id, reason";

#[derive(Debug, Default, Clone)]
pub struct EventFilter {
    pub mmsi: Option<Mmsi>,
    pub bbox: Option<BBox>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    pub kind: Option<EventKind>,
    pub class: Option<EventClass>,
    pub limit: i64,
}

impl Store {
    /// Insert an event. Returns false when it collides with an existing open gap.
    pub async fn insert_event(&self, e: &VesselEvent) -> Result<bool> {
        let r = sqlx::query(
            "INSERT INTO vessel_events (id, mmsi, kind, class, started_at, ended_at, lat, lon, details, neighbours, radar_check_id, reason)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12) ON CONFLICT DO NOTHING",
        )
        .bind(e.id)
        .bind(e.mmsi)
        .bind(e.kind.as_str())
        .bind(e.class.as_str())
        .bind(e.started_at)
        .bind(e.ended_at)
        .bind(e.lat)
        .bind(e.lon)
        .bind(&e.details)
        .bind(e.neighbours.as_ref().map(Json))
        .bind(e.radar_check_id)
        .bind(&e.reason)
        .execute(&self.pool)
        .await?;
        Ok(r.rows_affected() == 1)
    }

    /// Close the open gap of a ship; returns the event id if there was one.
    pub async fn close_open_gap(&self, mmsi: Mmsi, ended_at: DateTime<Utc>, details: serde_json::Value) -> Result<Option<Uuid>> {
        let r: Option<(Uuid,)> = sqlx::query_as(
            "UPDATE vessel_events SET ended_at = $2, details = details - 'open' || $3
             WHERE mmsi = $1 AND kind = 'gap' AND ended_at IS NULL RETURNING id",
        )
        .bind(mmsi)
        .bind(ended_at)
        .bind(details)
        .fetch_optional(&self.pool)
        .await?;
        Ok(r.map(|x| x.0))
    }

    pub async fn pending_events(&self, started_before: DateTime<Utc>, limit: i64) -> Result<Vec<VesselEvent>> {
        let rows: Vec<EventRow> =
            sqlx::query_as(&format!("SELECT {COLS} FROM vessel_events WHERE class = 'pending' AND started_at < $1 ORDER BY started_at LIMIT $2"))
                .bind(started_before)
                .bind(limit)
                .fetch_all(&self.pool)
                .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    pub async fn set_event_class(&self, id: Uuid, class: EventClass, stats: &NeighbourStats, reason: &str) -> Result<()> {
        sqlx::query("UPDATE vessel_events SET class = $2, neighbours = $3, reason = $4, classified_at = now() WHERE id = $1")
            .bind(id)
            .bind(class.as_str())
            .bind(Json(stats))
            .bind(reason)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn set_event_radar(&self, id: Uuid, check: Uuid) -> Result<()> {
        sqlx::query("UPDATE vessel_events SET radar_check_id = $2 WHERE id = $1").bind(id).bind(check).execute(&self.pool).await?;
        Ok(())
    }

    /// (neighbours, affected) around an anomaly.
    ///
    /// Neighbours = other ships that reported positions within the radius during the
    /// window, plus ships whose own anomaly started within the radius (jammed ships'
    /// AIS may have been "teleported" elsewhere, so they can be missing from positions).
    pub async fn neighbour_counts(&self, mmsi: Option<Mmsi>, lat: f64, lon: f64, t0: DateTime<Utc>, t1: DateTime<Utc>, radius_m: f64) -> Result<(i32, i32)> {
        let env = envelope(lat, lon, radius_m);
        let (n, a): (i64, i64) = sqlx::query_as(
            "WITH pt AS (SELECT ST_SetSRID(ST_MakePoint($2, $1), 4326) AS g,
                                ST_MakeEnvelope($6, $7, $8, $9, 4326) AS env),
             nb AS (
               SELECT DISTINCT p.mmsi FROM ais_positions p, pt
               WHERE p.ts BETWEEN $3 AND $4 AND p.mmsi IS DISTINCT FROM $10
                 AND p.geom && pt.env AND ST_DWithin(p.geom::geography, pt.g::geography, $5)
             ),
             ev AS (
               SELECT DISTINCT e.mmsi FROM vessel_events e, pt
               WHERE e.mmsi IS NOT NULL AND e.mmsi IS DISTINCT FROM $10
                 AND e.kind IN ('jump', 'freeze', 'gap')
                 AND e.started_at BETWEEN $3 AND $4
                 AND (e.mmsi IN (SELECT mmsi FROM nb)
                      OR (e.geom && pt.env AND ST_DWithin(e.geom::geography, pt.g::geography, $5)))
             )
             SELECT (SELECT count(*) FROM (SELECT mmsi FROM nb UNION SELECT mmsi FROM ev) u),
                    (SELECT count(*) FROM ev)",
        )
        .bind(lat)
        .bind(lon)
        .bind(t0)
        .bind(t1)
        .bind(radius_m)
        .bind(env.min_lon)
        .bind(env.min_lat)
        .bind(env.max_lon)
        .bind(env.max_lat)
        .bind(mmsi)
        .fetch_one(&self.pool)
        .await?;
        Ok((n as i32, a as i32))
    }

    pub async fn get_event(&self, id: Uuid) -> Result<Option<VesselEvent>> {
        let r: Option<EventRow> = sqlx::query_as(&format!("SELECT {COLS} FROM vessel_events WHERE id = $1")).bind(id).fetch_optional(&self.pool).await?;
        Ok(r.map(Into::into))
    }

    pub async fn query_events(&self, f: &EventFilter) -> Result<Vec<VesselEvent>> {
        let b = f.bbox;
        let rows: Vec<EventRow> = sqlx::query_as(&format!(
            "SELECT {COLS} FROM vessel_events
             WHERE ($1::int8 IS NULL OR mmsi = $1)
               AND ($2::float8 IS NULL OR geom && ST_MakeEnvelope($2, $3, $4, $5, 4326))
               AND ($6::timestamptz IS NULL OR started_at >= $6)
               AND ($7::timestamptz IS NULL OR started_at <= $7)
               AND ($8::text IS NULL OR kind = $8)
               AND ($9::text IS NULL OR class = $9)
             ORDER BY started_at DESC LIMIT $10"
        ))
        .bind(f.mmsi)
        .bind(b.map(|b| b.min_lon))
        .bind(b.map(|b| b.min_lat))
        .bind(b.map(|b| b.max_lon))
        .bind(b.map(|b| b.max_lat))
        .bind(f.from)
        .bind(f.to)
        .bind(f.kind.map(|k| k.as_str()))
        .bind(f.class.map(|c| c.as_str()))
        .bind(f.limit.clamp(1, 5000))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// Lifetime counts plus anomaly hotspots for a vessel.
    pub async fn vessel_history(&self, mmsi: Mmsi) -> Result<VesselHistory> {
        let (total, jammed, suspicious, dark, gaps): (i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT count(*),
                    count(*) FILTER (WHERE class = 'jammed'),
                    count(*) FILTER (WHERE class = 'suspicious' AND kind IN ('jump', 'freeze', 'radar_mismatch')),
                    count(*) FILTER (WHERE class = 'suspicious' AND kind = 'gap'),
                    count(*) FILTER (WHERE kind = 'gap')
             FROM vessel_events WHERE mmsi = $1",
        )
        .bind(mmsi)
        .fetch_one(&self.pool)
        .await?;
        let (violations, clears): (i64, i64) = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE outcome = 'violation'), count(*) FILTER (WHERE outcome = 'clear')
             FROM reports WHERE mmsi = $1 AND outcome IS NOT NULL",
        )
        .bind(mmsi)
        .fetch_one(&self.pool)
        .await?;
        let pts: Vec<(f64, f64)> =
            sqlx::query_as("SELECT lat, lon FROM vessel_events WHERE mmsi = $1 AND class IN ('jammed', 'suspicious') ORDER BY started_at DESC LIMIT 5000")
                .bind(mmsi)
                .fetch_all(&self.pool)
                .await?;

        let mut cells: std::collections::HashMap<u64, i64> = Default::default();
        for (lat, lon) in pts {
            if let Ok(ll) = h3o::LatLng::new(lat, lon) {
                *cells.entry(u64::from(ll.to_cell(h3o::Resolution::Four))).or_default() += 1;
            }
        }
        let mut hotspots: Vec<Hotspot> = cells
            .into_iter()
            .filter_map(|(c, count)| {
                let cell = h3o::CellIndex::try_from(c).ok()?;
                let ll = h3o::LatLng::from(cell);
                Some(Hotspot { h3: cell.to_string(), lat: ll.lat(), lon: ll.lng(), count })
            })
            .collect();
        hotspots.sort_by_key(|h| std::cmp::Reverse(h.count));
        hotspots.truncate(20);

        Ok(VesselHistory { mmsi, total_events: total, jammed, suspicious, dark, gaps, past_violations: violations, past_clears: clears, hotspots })
    }
}
