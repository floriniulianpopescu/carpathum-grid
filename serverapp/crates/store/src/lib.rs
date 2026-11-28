//! PostgreSQL + PostGIS persistence. Runtime-checked queries (no DB needed at build time).
#![allow(clippy::type_complexity)]

pub mod auth;
pub mod events;
pub mod gpsjam;
pub mod maintenance;
pub mod positions;
pub mod radar;
pub mod reports;
pub mod tripwires;

use std::{collections::HashSet, str::FromStr, sync::Arc, time::Duration};

use chrono::NaiveDate;
use engine::Rules;
use parking_lot::Mutex;
use sqlx::{
    postgres::{PgConnectOptions, PgPoolOptions},
    ConnectOptions, PgPool,
};
use uuid::Uuid;

pub use sqlx::Error;
pub type Result<T> = std::result::Result<T, sqlx::Error>;

#[derive(Clone)]
pub struct Store {
    pub pool: PgPool,
    /// Day partitions known to exist, so inserts don't re-check every batch.
    partitions: Arc<Mutex<HashSet<NaiveDate>>>,
}

impl Store {
    pub async fn connect(url: &str, max_connections: u32) -> Result<Self> {
        let opts = PgConnectOptions::from_str(url)?
            .log_slow_statements(tracing::log::LevelFilter::Warn, Duration::from_millis(500))
            .log_statements(tracing::log::LevelFilter::Trace);
        let pool = PgPoolOptions::new()
            .max_connections(max_connections)
            .min_connections(1)
            .acquire_timeout(Duration::from_secs(10))
            .idle_timeout(Duration::from_secs(300))
            .connect_with(opts)
            .await?;
        Ok(Self { pool, partitions: Arc::default() })
    }

    pub async fn migrate(&self) -> std::result::Result<(), sqlx::migrate::MigrateError> {
        sqlx::migrate!("../../migrations").run(&self.pool).await
    }

    pub async fn ping(&self) -> Result<()> {
        sqlx::query("SELECT 1").execute(&self.pool).await.map(|_| ())
    }

    pub async fn load_rules(&self) -> Result<Rules> {
        let row: Option<(sqlx::types::Json<Rules>,)> = sqlx::query_as("SELECT rules FROM engine_rules WHERE id = 1").fetch_optional(&self.pool).await?;
        match row {
            Some((r,)) => Ok(r.0),
            None => {
                let r = Rules::default();
                self.save_rules(&r, None).await?;
                Ok(r)
            }
        }
    }

    pub async fn save_rules(&self, rules: &Rules, by: Option<Uuid>) -> Result<()> {
        sqlx::query(
            "INSERT INTO engine_rules (id, rules, updated_by) VALUES (1, $1, $2)
             ON CONFLICT (id) DO UPDATE SET rules = EXCLUDED.rules, updated_by = EXCLUDED.updated_by, updated_at = now()",
        )
        .bind(sqlx::types::Json(rules))
        .bind(by)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// A runtime switch from `app_settings` (None if never set).
    pub async fn setting<T: serde::de::DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let row: Option<(serde_json::Value,)> = sqlx::query_as("SELECT value FROM app_settings WHERE key = $1").bind(key).fetch_optional(&self.pool).await?;
        Ok(row.and_then(|(v,)| serde_json::from_value(v).ok()))
    }

    pub async fn set_setting<T: serde::Serialize>(&self, key: &str, value: &T, by: Option<Uuid>) -> Result<()> {
        sqlx::query(
            "INSERT INTO app_settings (key, value, updated_by) VALUES ($1, $2, $3)
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_by = EXCLUDED.updated_by, updated_at = now()",
        )
        .bind(key)
        .bind(sqlx::types::Json(value))
        .bind(by)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn audit(&self, org: Option<Uuid>, user: Option<Uuid>, key: Option<Uuid>, action: &str, target: Option<&str>, details: serde_json::Value) {
        let r = sqlx::query("INSERT INTO audit_log (org_id, user_id, api_key_id, action, target, details) VALUES ($1,$2,$3,$4,$5,$6)")
            .bind(org)
            .bind(user)
            .bind(key)
            .bind(action)
            .bind(target)
            .bind(details)
            .execute(&self.pool)
            .await;
        if let Err(e) = r {
            tracing::warn!(error = %e, action, "audit write failed");
        }
    }
}

/// Parse a DB text column into a domain enum, falling back on bad data.
pub(crate) fn parse_or<T: FromStr>(s: &str, default: T) -> T {
    s.parse().unwrap_or(default)
}

/// Degree envelope around a point for index-friendly prefiltering.
pub(crate) fn envelope(lat: f64, lon: f64, radius_m: f64) -> domain::BBox {
    domain::BBox::around(lat, lon, radius_m / 1000.0 * 1.05)
}
