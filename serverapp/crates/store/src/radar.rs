use chrono::{DateTime, Utc};
use domain::{BBox, Mmsi, RadarCheck, RadarCheckStatus, RadarDetection};
use uuid::Uuid;

use crate::{envelope, parse_or, Result, Store};

#[derive(sqlx::FromRow)]
struct CheckRow {
    id: Uuid,
    status: String,
    min_lon: f64,
    min_lat: f64,
    max_lon: f64,
    max_lat: f64,
    window_from: DateTime<Utc>,
    window_to: DateTime<Utc>,
    acquired_at: Option<DateTime<Utc>>,
    scene_id: Option<String>,
    source: String,
    reason: String,
    error: Option<String>,
    created_at: DateTime<Utc>,
}

#[derive(sqlx::FromRow)]
struct DetRow {
    id: Uuid,
    check_id: Uuid,
    lat: f64,
    lon: f64,
    peak_db: f32,
    pixels: i32,
    matched_mmsi: Option<i64>,
    match_distance_m: Option<f32>,
}

impl From<&DetRow> for RadarDetection {
    fn from(r: &DetRow) -> Self {
        RadarDetection {
            id: r.id,
            lat: r.lat,
            lon: r.lon,
            peak_db: r.peak_db,
            pixels: r.pixels,
            matched_mmsi: r.matched_mmsi,
            match_distance_m: r.match_distance_m,
        }
    }
}

const CHECK_COLS: &str = "id, status, min_lon, min_lat, max_lon, max_lat, window_from, window_to, acquired_at, scene_id, source, reason, error, created_at";

/// An unmatched radar target, for linking with tripwire alerts.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct DarkTarget {
    pub id: Uuid,
    pub check_id: Uuid,
    pub acquired_at: DateTime<Utc>,
    pub lat: f64,
    pub lon: f64,
}

impl Store {
    pub async fn create_radar_check(&self, bbox: &BBox, from: DateTime<Utc>, to: DateTime<Utc>, source: &str, reason: &str) -> Result<Uuid> {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO radar_checks (id, status, min_lon, min_lat, max_lon, max_lat, window_from, window_to, source, reason)
             VALUES ($1, 'pending', $2, $3, $4, $5, $6, $7, $8, $9)",
        )
        .bind(id)
        .bind(bbox.min_lon)
        .bind(bbox.min_lat)
        .bind(bbox.max_lon)
        .bind(bbox.max_lat)
        .bind(from)
        .bind(to)
        .bind(source)
        .bind(reason)
        .execute(&self.pool)
        .await?;
        Ok(id)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn finish_radar_check(
        &self,
        id: Uuid,
        status: RadarCheckStatus,
        acquired_at: Option<DateTime<Utc>>,
        scene_id: Option<&str>,
        error: Option<&str>,
        detections: &[(f64, f64, f32, i32, Option<Mmsi>, Option<f32>)],
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("UPDATE radar_checks SET status = $2, acquired_at = $3, scene_id = $4, error = $5 WHERE id = $1")
            .bind(id)
            .bind(status.as_str())
            .bind(acquired_at)
            .bind(scene_id)
            .bind(error)
            .execute(&mut *tx)
            .await?;
        if let (Some(at), false) = (acquired_at, detections.is_empty()) {
            let ids: Vec<Uuid> = detections.iter().map(|_| Uuid::new_v4()).collect();
            let lat: Vec<f64> = detections.iter().map(|d| d.0).collect();
            let lon: Vec<f64> = detections.iter().map(|d| d.1).collect();
            let peak: Vec<f32> = detections.iter().map(|d| d.2).collect();
            let px: Vec<i32> = detections.iter().map(|d| d.3).collect();
            let mm: Vec<Option<i64>> = detections.iter().map(|d| d.4).collect();
            let md: Vec<Option<f32>> = detections.iter().map(|d| d.5).collect();
            sqlx::query(
                "INSERT INTO radar_detections (id, check_id, acquired_at, lat, lon, peak_db, pixels, matched_mmsi, match_distance_m)
                 SELECT u.id, $2, $3, u.lat, u.lon, u.peak, u.px, u.mm, u.md
                 FROM UNNEST($1::uuid[], $4::float8[], $5::float8[], $6::float4[], $7::int4[], $8::int8[], $9::float4[])
                      AS u(id, lat, lon, peak, px, mm, md)",
            )
            .bind(&ids)
            .bind(id)
            .bind(at)
            .bind(&lat)
            .bind(&lon)
            .bind(&peak)
            .bind(&px)
            .bind(&mm)
            .bind(&md)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await
    }

    /// A finished check that already covers this point and time window.
    pub async fn reusable_radar_check(&self, lat: f64, lon: f64, from: DateTime<Utc>, to: DateTime<Utc>) -> Result<Option<Uuid>> {
        let r: Option<(Uuid,)> = sqlx::query_as(
            "SELECT id FROM radar_checks
             WHERE status IN ('done', 'no_pass', 'pending')
               AND ST_Contains(bbox, ST_SetSRID(ST_MakePoint($2, $1), 4326))
               AND ((window_from <= $3 AND window_to >= $4)
                    OR (status = 'done' AND acquired_at BETWEEN $3 AND $4))
             ORDER BY (status = 'done') DESC, created_at DESC LIMIT 1",
        )
        .bind(lat)
        .bind(lon)
        .bind(from)
        .bind(to)
        .fetch_optional(&self.pool)
        .await?;
        Ok(r.map(|x| x.0))
    }

    pub async fn radar_checks(&self, ids: &[Uuid]) -> Result<Vec<RadarCheck>> {
        if ids.is_empty() {
            return Ok(vec![]);
        }
        let checks: Vec<CheckRow> =
            sqlx::query_as(&format!("SELECT {CHECK_COLS} FROM radar_checks WHERE id = ANY($1) ORDER BY created_at")).bind(ids).fetch_all(&self.pool).await?;
        let dets: Vec<DetRow> =
            sqlx::query_as("SELECT id, check_id, lat, lon, peak_db, pixels, matched_mmsi, match_distance_m FROM radar_detections WHERE check_id = ANY($1)")
                .bind(ids)
                .fetch_all(&self.pool)
                .await?;
        Ok(checks
            .into_iter()
            .map(|c| RadarCheck {
                id: c.id,
                status: parse_or(&c.status, RadarCheckStatus::Failed),
                bbox: BBox { min_lon: c.min_lon, min_lat: c.min_lat, max_lon: c.max_lon, max_lat: c.max_lat },
                window_from: c.window_from,
                window_to: c.window_to,
                acquired_at: c.acquired_at,
                scene_id: c.scene_id,
                source: c.source,
                reason: c.reason,
                detections: dets.iter().filter(|d| d.check_id == c.id).map(Into::into).collect(),
                error: c.error,
                created_at: c.created_at,
            })
            .collect())
    }

    pub async fn radar_check(&self, id: Uuid) -> Result<Option<RadarCheck>> {
        Ok(self.radar_checks(&[id]).await?.pop())
    }

    /// Checks whose box covers any of the given points in the window.
    pub async fn radar_checks_for_track(&self, pts: &[(f64, f64)], from: DateTime<Utc>, to: DateTime<Utc>) -> Result<Vec<Uuid>> {
        if pts.is_empty() {
            return Ok(vec![]);
        }
        let lat: Vec<f64> = pts.iter().map(|p| p.0).collect();
        let lon: Vec<f64> = pts.iter().map(|p| p.1).collect();
        let rows: Vec<(Uuid,)> = sqlx::query_as(
            "SELECT DISTINCT c.id FROM radar_checks c,
                    UNNEST($1::float8[], $2::float8[]) AS p(lat, lon)
             WHERE c.status = 'done' AND c.acquired_at BETWEEN $3 AND $4
               AND ST_Contains(c.bbox, ST_SetSRID(ST_MakePoint(p.lon, p.lat), 4326))",
        )
        .bind(&lat)
        .bind(&lon)
        .bind(from)
        .bind(to)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|r| r.0).collect())
    }

    pub async fn radar_detections(
        &self,
        b: &BBox,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        unmatched_only: bool,
        limit: i64,
    ) -> Result<Vec<(DateTime<Utc>, RadarDetection)>> {
        let rows: Vec<(DateTime<Utc>, Uuid, f64, f64, f32, i32, Option<i64>, Option<f32>)> = sqlx::query_as(
            "SELECT acquired_at, id, lat, lon, peak_db, pixels, matched_mmsi, match_distance_m FROM radar_detections
             WHERE acquired_at BETWEEN $5 AND $6 AND geom && ST_MakeEnvelope($1, $2, $3, $4, 4326)
               AND (NOT $7 OR matched_mmsi IS NULL)
             ORDER BY acquired_at DESC LIMIT $8",
        )
        .bind(b.min_lon)
        .bind(b.min_lat)
        .bind(b.max_lon)
        .bind(b.max_lat)
        .bind(from)
        .bind(to)
        .bind(unmatched_only)
        .bind(limit.clamp(1, 10_000))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(at, id, lat, lon, peak_db, pixels, matched_mmsi, match_distance_m)| {
                (at, RadarDetection { id, lat, lon, peak_db, pixels, matched_mmsi, match_distance_m })
            })
            .collect())
    }

    pub async fn dark_targets_near(&self, lat: f64, lon: f64, radius_m: f64, from: DateTime<Utc>, to: DateTime<Utc>) -> Result<Vec<DarkTarget>> {
        let env = envelope(lat, lon, radius_m);
        sqlx::query_as(
            "SELECT id, check_id, acquired_at, lat, lon FROM radar_detections
             WHERE matched_mmsi IS NULL AND acquired_at BETWEEN $3 AND $4
               AND geom && ST_MakeEnvelope($6, $7, $8, $9, 4326)
               AND ST_DWithin(geom::geography, ST_SetSRID(ST_MakePoint($2, $1), 4326)::geography, $5)",
        )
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
        .await
    }
}
