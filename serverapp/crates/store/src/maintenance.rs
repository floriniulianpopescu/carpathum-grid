use chrono::{Duration, NaiveDate, Utc};

use crate::{Result, Store};

#[derive(Debug, Default)]
pub struct MaintenanceReport {
    pub partitions_downsampled: Vec<NaiveDate>,
    pub ds_rows_deleted: u64,
}

impl Store {
    /// Existing raw partitions (by day), oldest first.
    pub async fn raw_partitions(&self) -> Result<Vec<NaiveDate>> {
        let rows: Vec<(String,)> = sqlx::query_as(
            "SELECT c.relname::text FROM pg_inherits i
             JOIN pg_class c ON c.oid = i.inhrelid
             JOIN pg_class p ON p.oid = i.inhparent
             WHERE p.relname = 'ais_positions' ORDER BY 1",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().filter_map(|(n,)| NaiveDate::parse_from_str(n.trim_start_matches("ais_positions_p"), "%Y%m%d").ok()).collect())
    }

    /// Downsample raw partitions older than `raw_days` into `ais_positions_ds`
    /// (one point per ship per `bucket_min`), drop them, and prune the
    /// downsampled table beyond `ds_days`.
    pub async fn run_retention(&self, raw_days: i64, bucket_min: i64, ds_days: i64) -> Result<MaintenanceReport> {
        let mut rep = MaintenanceReport::default();
        let cutoff = Utc::now().date_naive() - Duration::days(raw_days);
        let bucket_s = (bucket_min * 60).max(60);
        for day in self.raw_partitions().await? {
            if day >= cutoff {
                continue;
            }
            let name = format!("ais_positions_p{}", day.format("%Y%m%d"));
            let mut tx = self.pool.begin().await?;
            sqlx::query(&format!(
                "INSERT INTO ais_positions_ds (mmsi, ts, lat, lon, sog, cog)
                 SELECT DISTINCT ON (mmsi, floor(extract(epoch FROM ts) / {bucket_s})) mmsi, ts, lat, lon, sog, cog
                 FROM {name} ORDER BY mmsi, floor(extract(epoch FROM ts) / {bucket_s}), ts
                 ON CONFLICT DO NOTHING"
            ))
            .execute(&mut *tx)
            .await?;
            sqlx::query(&format!("DROP TABLE {name}")).execute(&mut *tx).await?;
            tx.commit().await?;
            self.partitions.lock().remove(&day);
            tracing::info!(%day, "raw AIS partition downsampled and dropped");
            rep.partitions_downsampled.push(day);
        }
        rep.ds_rows_deleted = sqlx::query("DELETE FROM ais_positions_ds WHERE ts < now() - make_interval(days => $1)")
            .bind(ds_days as i32)
            .execute(&self.pool)
            .await?
            .rows_affected();
        Ok(rep)
    }

    pub async fn db_size_bytes(&self) -> Result<i64> {
        let (n,): (i64,) = sqlx::query_as("SELECT pg_database_size(current_database())").fetch_one(&self.pool).await?;
        Ok(n)
    }
}
