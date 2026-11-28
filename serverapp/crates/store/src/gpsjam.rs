use chrono::NaiveDate;
use domain::BBox;

use crate::{Result, Store};

#[derive(Debug, Clone)]
pub struct CellRow {
    pub h3: u64,
    pub good: i32,
    pub bad: i32,
    pub lat: f64,
    pub lon: f64,
}

impl Store {
    pub async fn upsert_gpsjam(&self, day: NaiveDate, cells: &[CellRow]) -> Result<u64> {
        if cells.is_empty() {
            return Ok(0);
        }
        let h3: Vec<i64> = cells.iter().map(|c| c.h3 as i64).collect();
        let good: Vec<i32> = cells.iter().map(|c| c.good).collect();
        let bad: Vec<i32> = cells.iter().map(|c| c.bad).collect();
        let pct: Vec<f32> = cells.iter().map(|c| if c.good + c.bad > 0 { c.bad as f32 / (c.good + c.bad) as f32 } else { 0.0 }).collect();
        let lat: Vec<f64> = cells.iter().map(|c| c.lat).collect();
        let lon: Vec<f64> = cells.iter().map(|c| c.lon).collect();
        let r = sqlx::query(
            "INSERT INTO gpsjam_cells (day, h3, good, bad, pct_bad, lat, lon)
             SELECT $1, * FROM UNNEST($2::int8[], $3::int4[], $4::int4[], $5::float4[], $6::float8[], $7::float8[])
             ON CONFLICT (day, h3) DO UPDATE SET good = EXCLUDED.good, bad = EXCLUDED.bad, pct_bad = EXCLUDED.pct_bad",
        )
        .bind(day)
        .bind(&h3)
        .bind(&good)
        .bind(&bad)
        .bind(&pct)
        .bind(&lat)
        .bind(&lon)
        .execute(&self.pool)
        .await?;
        Ok(r.rows_affected())
    }

    pub async fn gpsjam_has_day(&self, day: NaiveDate) -> Result<bool> {
        let (b,): (bool,) = sqlx::query_as("SELECT EXISTS (SELECT 1 FROM gpsjam_cells WHERE day = $1)").bind(day).fetch_one(&self.pool).await?;
        Ok(b)
    }

    /// Share of bad aircraft for the cell containing a point, using the given
    /// day or the most recent earlier day within a week (GPSJam lags ~1 day).
    pub async fn gpsjam_at(&self, day: NaiveDate, lat: f64, lon: f64) -> Result<Option<f32>> {
        let Ok(ll) = h3o::LatLng::new(lat, lon) else { return Ok(None) };
        let cell = u64::from(ll.to_cell(h3o::Resolution::Four)) as i64;
        let r: Option<(f32,)> = sqlx::query_as("SELECT pct_bad FROM gpsjam_cells WHERE h3 = $1 AND day <= $2 AND day > $2 - 7 ORDER BY day DESC LIMIT 1")
            .bind(cell)
            .bind(day)
            .fetch_optional(&self.pool)
            .await?;
        Ok(r.map(|x| x.0))
    }

    pub async fn gpsjam_cells(&self, day: NaiveDate, b: &BBox) -> Result<Vec<(i64, i32, i32, f32)>> {
        sqlx::query_as(
            "SELECT h3, good, bad, pct_bad FROM gpsjam_cells
             WHERE day = $1 AND lat BETWEEN $2 AND $3 AND lon BETWEEN $4 AND $5",
        )
        .bind(day)
        .bind(b.min_lat)
        .bind(b.max_lat)
        .bind(b.min_lon)
        .bind(b.max_lon)
        .fetch_all(&self.pool)
        .await
    }

    pub async fn gpsjam_latest_day(&self) -> Result<Option<NaiveDate>> {
        let (d,): (Option<NaiveDate>,) = sqlx::query_as("SELECT max(day) FROM gpsjam_cells").fetch_one(&self.pool).await?;
        Ok(d)
    }
}
