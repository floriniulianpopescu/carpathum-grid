use std::collections::{BTreeSet, HashMap};

use chrono::{DateTime, Duration, NaiveDate, Utc};
use domain::{AisPosition, BBox, Mmsi, PositionSource, TrackPoint, Vessel, VesselStatic};

use crate::{Result, Store};

fn source_code(s: PositionSource) -> i16 {
    match s {
        PositionSource::Aisstream => 0,
        PositionSource::Replay => 1,
        PositionSource::Mock => 2,
    }
}

#[derive(sqlx::FromRow)]
struct VesselRow {
    mmsi: i64,
    imo: Option<i64>,
    name: Option<String>,
    callsign: Option<String>,
    ship_type: Option<i16>,
    destination: Option<String>,
    first_seen: DateTime<Utc>,
    last_seen: DateTime<Utc>,
}

impl From<VesselRow> for Vessel {
    fn from(r: VesselRow) -> Self {
        Vessel {
            mmsi: r.mmsi,
            imo: r.imo,
            name: r.name,
            callsign: r.callsign,
            ship_type: r.ship_type,
            destination: r.destination,
            first_seen: r.first_seen,
            last_seen: r.last_seen,
        }
    }
}

/// A raw fix used for radar matching / track work.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Fix {
    pub mmsi: i64,
    pub ts: DateTime<Utc>,
    pub lat: f64,
    pub lon: f64,
}

impl Store {
    /// Create daily partitions for the given days if missing (idempotent, cached).
    pub async fn ensure_partitions(&self, days: impl IntoIterator<Item = NaiveDate>) -> Result<()> {
        let missing: Vec<NaiveDate> = {
            let known = self.partitions.lock();
            days.into_iter().filter(|d| !known.contains(d)).collect::<BTreeSet<_>>().into_iter().collect()
        };
        for day in missing {
            let next = day + Duration::days(1);
            let sql = format!(
                "CREATE TABLE IF NOT EXISTS ais_positions_p{} PARTITION OF ais_positions FOR VALUES FROM ('{}') TO ('{}')",
                day.format("%Y%m%d"),
                day,
                next
            );
            sqlx::query(&sql).execute(&self.pool).await?;
            self.partitions.lock().insert(day);
        }
        Ok(())
    }

    /// Bulk insert in one round trip with UNNEST.
    pub async fn insert_positions(&self, batch: &[AisPosition]) -> Result<u64> {
        if batch.is_empty() {
            return Ok(0);
        }
        self.ensure_partitions(batch.iter().map(|p| p.ts.date_naive())).await?;
        let n = batch.len();
        let (mut mmsi, mut ts, mut lat, mut lon) = (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n));
        let (mut sog, mut cog, mut hdg, mut nav, mut src) =
            (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n));
        for p in batch {
            mmsi.push(p.mmsi);
            ts.push(p.ts);
            lat.push(p.lat);
            lon.push(p.lon);
            sog.push(p.sog);
            cog.push(p.cog);
            hdg.push(p.heading);
            nav.push(p.nav_status);
            src.push(source_code(p.source));
        }
        let res = sqlx::query(
            "INSERT INTO ais_positions (mmsi, ts, lat, lon, sog, cog, heading, nav_status, source)
             SELECT * FROM UNNEST($1::int8[], $2::timestamptz[], $3::float8[], $4::float8[], $5::float4[], $6::float4[], $7::float4[], $8::int2[], $9::int2[])",
        )
        .bind(&mmsi)
        .bind(&ts)
        .bind(&lat)
        .bind(&lon)
        .bind(&sog)
        .bind(&cog)
        .bind(&hdg)
        .bind(&nav)
        .bind(&src)
        .execute(&self.pool)
        .await?;

        // Keep vessels.first_seen/last_seen current (one row per ship per batch).
        let mut span: HashMap<Mmsi, (DateTime<Utc>, DateTime<Utc>)> = HashMap::new();
        for p in batch {
            span.entry(p.mmsi)
                .and_modify(|s| {
                    s.0 = s.0.min(p.ts);
                    s.1 = s.1.max(p.ts)
                })
                .or_insert((p.ts, p.ts));
        }
        let (mut vm, mut vf, mut vl) = (vec![], vec![], vec![]);
        for (m, (f, l)) in span {
            vm.push(m);
            vf.push(f);
            vl.push(l);
        }
        sqlx::query(
            "INSERT INTO vessels (mmsi, first_seen, last_seen)
             SELECT * FROM UNNEST($1::int8[], $2::timestamptz[], $3::timestamptz[])
             ON CONFLICT (mmsi) DO UPDATE SET
               first_seen = LEAST(vessels.first_seen, EXCLUDED.first_seen),
               last_seen = GREATEST(vessels.last_seen, EXCLUDED.last_seen)",
        )
        .bind(&vm)
        .bind(&vf)
        .bind(&vl)
        .execute(&self.pool)
        .await?;
        Ok(res.rows_affected())
    }

    pub async fn upsert_static(&self, s: &VesselStatic, seen: DateTime<Utc>) -> Result<()> {
        sqlx::query(
            "INSERT INTO vessels (mmsi, imo, name, callsign, ship_type, destination, first_seen, last_seen)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $7)
             ON CONFLICT (mmsi) DO UPDATE SET
               imo = COALESCE(EXCLUDED.imo, vessels.imo),
               name = COALESCE(EXCLUDED.name, vessels.name),
               callsign = COALESCE(EXCLUDED.callsign, vessels.callsign),
               ship_type = COALESCE(EXCLUDED.ship_type, vessels.ship_type),
               destination = COALESCE(EXCLUDED.destination, vessels.destination),
               last_seen = GREATEST(vessels.last_seen, EXCLUDED.last_seen)",
        )
        .bind(s.mmsi)
        .bind(s.imo)
        .bind(s.name.as_deref().map(str::trim).filter(|x| !x.is_empty()))
        .bind(s.callsign.as_deref().map(str::trim).filter(|x| !x.is_empty()))
        .bind(s.ship_type)
        .bind(s.destination.as_deref().map(str::trim).filter(|x| !x.is_empty()))
        .bind(seen)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn vessel(&self, mmsi: Mmsi) -> Result<Option<Vessel>> {
        let r: Option<VesselRow> = sqlx::query_as("SELECT * FROM vessels WHERE mmsi = $1").bind(mmsi).fetch_optional(&self.pool).await?;
        Ok(r.map(Into::into))
    }

    /// Search by MMSI, IMO or (fuzzy) name.
    pub async fn search_vessels(&self, q: &str, limit: i64) -> Result<Vec<Vessel>> {
        let q = q.trim();
        let num: Option<i64> = q.parse().ok();
        let rows: Vec<VesselRow> = sqlx::query_as(
            "SELECT * FROM vessels
             WHERE ($1::int8 IS NOT NULL AND (mmsi = $1 OR imo = $1 OR mmsi::text LIKE $2 || '%'))
                OR ($1::int8 IS NULL AND name ILIKE '%' || $2 || '%')
             ORDER BY (name ILIKE $2) DESC, similarity(coalesce(name, ''), $2) DESC, last_seen DESC
             LIMIT $3",
        )
        .bind(num)
        .bind(q)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    /// All known names, used to warm the live cache.
    pub async fn vessel_names(&self) -> Result<Vec<(Mmsi, String)>> {
        sqlx::query_as("SELECT mmsi, name FROM vessels WHERE name IS NOT NULL").fetch_all(&self.pool).await
    }

    /// Track from raw + downsampled storage, thinned to at most `max_points`.
    pub async fn track(&self, mmsi: Mmsi, from: DateTime<Utc>, to: DateTime<Utc>, max_points: usize) -> Result<Vec<TrackPoint>> {
        let rows: Vec<(DateTime<Utc>, f64, f64, Option<f32>, Option<f32>)> = sqlx::query_as(
            "SELECT ts, lat, lon, sog, cog FROM ais_positions WHERE mmsi = $1 AND ts BETWEEN $2 AND $3
             UNION ALL
             SELECT ts, lat, lon, sog, cog FROM ais_positions_ds WHERE mmsi = $1 AND ts BETWEEN $2 AND $3
             ORDER BY ts",
        )
        .bind(mmsi)
        .bind(from)
        .bind(to)
        .fetch_all(&self.pool)
        .await?;
        let step = rows.len().div_ceil(max_points.max(2)).max(1);
        let last = rows.len().saturating_sub(1);
        Ok(rows
            .into_iter()
            .enumerate()
            .filter(|(i, _)| i % step == 0 || *i == last)
            .map(|(_, (ts, lat, lon, sog, cog))| TrackPoint { ts, lat, lon, sog, cog })
            .collect())
    }

    pub async fn count_positions(&self, mmsi: Mmsi, from: DateTime<Utc>, to: DateTime<Utc>) -> Result<i64> {
        let (n,): (i64,) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM ais_positions WHERE mmsi = $1 AND ts BETWEEN $2 AND $3)
                  + (SELECT count(*) FROM ais_positions_ds WHERE mmsi = $1 AND ts BETWEEN $2 AND $3)",
        )
        .bind(mmsi)
        .bind(from)
        .bind(to)
        .fetch_one(&self.pool)
        .await?;
        Ok(n)
    }

    /// All raw fixes in a box and time window, ordered by ship then time.
    pub async fn fixes_in_box(&self, b: &BBox, from: DateTime<Utc>, to: DateTime<Utc>) -> Result<Vec<Fix>> {
        sqlx::query_as(
            "SELECT mmsi, ts, lat, lon FROM ais_positions
             WHERE ts BETWEEN $5 AND $6 AND geom && ST_MakeEnvelope($1, $2, $3, $4, 4326)
             ORDER BY mmsi, ts",
        )
        .bind(b.min_lon)
        .bind(b.min_lat)
        .bind(b.max_lon)
        .bind(b.max_lat)
        .bind(from)
        .bind(to)
        .fetch_all(&self.pool)
        .await
    }

    /// Last position per ship since `since` (to warm the live map after restart).
    pub async fn latest_positions(&self, since: DateTime<Utc>) -> Result<Vec<AisPosition>> {
        let rows: Vec<(i64, DateTime<Utc>, f64, f64, Option<f32>, Option<f32>, Option<f32>, Option<i16>)> = sqlx::query_as(
            "SELECT DISTINCT ON (mmsi) mmsi, ts, lat, lon, sog, cog, heading, nav_status
             FROM ais_positions WHERE ts >= $1 ORDER BY mmsi, ts DESC",
        )
        .bind(since)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(mmsi, ts, lat, lon, sog, cog, heading, nav_status)| AisPosition {
                mmsi,
                ts,
                lat,
                lon,
                sog,
                cog,
                heading,
                nav_status,
                source: PositionSource::Aisstream,
            })
            .collect())
    }
}
