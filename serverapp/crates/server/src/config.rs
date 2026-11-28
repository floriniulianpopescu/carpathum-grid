//! Configuration from environment variables (and `.env`). See `.env.example`.

use std::{net::SocketAddr, path::PathBuf};

use anyhow::{bail, Context};
use domain::BBox;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AisSource {
    Aisstream,
    Mock,
    Replay,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadarSource {
    Sentinel,
    Mock,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KineisSource {
    Mqtt,
    Mock,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpsjamSource {
    Gpsjam,
    Mock,
    None,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    pub db_max_connections: u32,
    pub bind: SocketAddr,
    pub jwt_secret: String,
    pub access_ttl_min: i64,
    pub refresh_ttl_days: i64,
    pub cors_origins: Vec<String>,
    pub area: BBox,

    pub ais_source: AisSource,
    pub aisstream_api_key: Option<String>,
    pub ais_record_file: Option<PathBuf>,
    pub replay_file: Option<PathBuf>,
    pub replay_speed: f64,
    pub mock_backfill_hours: i64,
    pub store_min_interval_s: i64,

    pub radar_source: RadarSource,
    pub cdse_client_id: Option<String>,
    pub cdse_client_secret: Option<String>,
    pub radar_daily_limit: u32,
    pub mock_radar_interval_h: i64,

    pub kineis_source: KineisSource,
    pub mqtt_host: Option<String>,
    pub mqtt_port: u16,
    pub mqtt_username: String,
    pub mqtt_password: String,
    pub mqtt_topics: Vec<String>,
    pub mqtt_client_id: String,
    pub mqtt_tls: bool,
    pub kineis_mock_interval_min: u64,

    pub gpsjam_source: GpsjamSource,
    pub gpsjam_base_url: String,

    pub retention_raw_days: i64,
    pub retention_ds_days: i64,
    pub downsample_min: i64,
    /// Safety valve for a small disk: drop the oldest raw day while above this.
    pub db_max_size_mb: i64,
}

fn var(k: &str) -> Option<String> {
    std::env::var(k).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn num<T: std::str::FromStr>(k: &str, default: T) -> anyhow::Result<T>
where
    T::Err: std::fmt::Display,
{
    match var(k) {
        Some(v) => v.parse().map_err(|e| anyhow::anyhow!("{k}: {e}")),
        None => Ok(default),
    }
}

fn flag(k: &str, default: bool) -> bool {
    var(k).map(|v| matches!(v.to_lowercase().as_str(), "1" | "true" | "yes" | "on")).unwrap_or(default)
}

pub fn parse_bbox(s: &str) -> anyhow::Result<BBox> {
    let v: Vec<f64> = s.split(',').map(|x| x.trim().parse()).collect::<Result<_, _>>().context("bbox must be 4 numbers")?;
    let [min_lon, min_lat, max_lon, max_lat] = v[..] else { bail!("bbox must be min_lon,min_lat,max_lon,max_lat") };
    Ok(BBox { min_lon, min_lat, max_lon, max_lat })
}

/// Whole Black Sea plus the lower Danube (Brăila / Galați / Tulcea / Sulina).
pub const DEFAULT_AREA: &str = "27.2,40.8,42.0,47.0";

pub const DEFAULT_CORS: &str =
    "tauri://localhost,http://tauri.localhost,https://tauri.localhost,http://localhost:1420,http://localhost:5173,http://localhost:4173";

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        let aisstream_api_key = var("AISSTREAM_API_KEY");
        let replay_file = var("REPLAY_FILE").map(PathBuf::from);
        let ais_source = match var("AIS_SOURCE").as_deref() {
            Some("aisstream") => AisSource::Aisstream,
            Some("mock") => AisSource::Mock,
            Some("replay") => AisSource::Replay,
            Some("none") => AisSource::None,
            Some(o) => bail!("AIS_SOURCE must be aisstream|mock|replay|none, got {o}"),
            None if aisstream_api_key.is_some() => AisSource::Aisstream,
            None => AisSource::Mock,
        };
        if ais_source == AisSource::Aisstream && aisstream_api_key.is_none() {
            bail!("AIS_SOURCE=aisstream needs AISSTREAM_API_KEY");
        }
        if ais_source == AisSource::Replay && replay_file.is_none() {
            bail!("AIS_SOURCE=replay needs REPLAY_FILE");
        }

        let cdse_client_id = var("CDSE_CLIENT_ID");
        let cdse_client_secret = var("CDSE_CLIENT_SECRET");
        let has_cdse = cdse_client_id.is_some() && cdse_client_secret.is_some();
        let radar_source = match var("RADAR_SOURCE").as_deref() {
            Some("sentinel") if has_cdse => RadarSource::Sentinel,
            Some("sentinel") => bail!("RADAR_SOURCE=sentinel needs CDSE_CLIENT_ID and CDSE_CLIENT_SECRET"),
            Some("mock") => RadarSource::Mock,
            Some("none") => RadarSource::None,
            Some(o) => bail!("RADAR_SOURCE must be sentinel|mock|none, got {o}"),
            None if has_cdse => RadarSource::Sentinel,
            None if ais_source == AisSource::Mock => RadarSource::Mock,
            None => RadarSource::None,
        };
        if radar_source == RadarSource::Mock && ais_source != AisSource::Mock {
            bail!("RADAR_SOURCE=mock only makes sense with AIS_SOURCE=mock (mock radar sees the mock world)");
        }

        let mqtt_host = var("KINEIS_MQTT_HOST");
        let kineis_source = match var("KINEIS_SOURCE").as_deref() {
            Some("mqtt") if mqtt_host.is_some() => KineisSource::Mqtt,
            Some("mqtt") => bail!("KINEIS_SOURCE=mqtt needs KINEIS_MQTT_HOST"),
            Some("mock") => KineisSource::Mock,
            Some("none") => KineisSource::None,
            Some(o) => bail!("KINEIS_SOURCE must be mqtt|mock|none, got {o}"),
            None if mqtt_host.is_some() => KineisSource::Mqtt,
            None => KineisSource::Mock,
        };

        let gpsjam_source = match var("GPSJAM_SOURCE").as_deref() {
            Some("gpsjam") | None if ais_source != AisSource::Mock => GpsjamSource::Gpsjam,
            Some("gpsjam") => GpsjamSource::Gpsjam,
            None => GpsjamSource::Mock,
            Some("mock") => GpsjamSource::Mock,
            Some("none") => GpsjamSource::None,
            Some(o) => bail!("GPSJAM_SOURCE must be gpsjam|mock|none, got {o}"),
        };

        let jwt_secret = match var("JWT_SECRET") {
            Some(s) if s.len() >= 32 => s,
            Some(_) => bail!("JWT_SECRET must be at least 32 characters"),
            None if flag("DEV_MODE", false) => {
                tracing::warn!("JWT_SECRET not set: using a random one (tokens won't survive restarts)");
                use rand::Rng;
                (0..48).map(|_| rand::thread_rng().sample(rand::distributions::Alphanumeric) as char).collect()
            }
            None => bail!("JWT_SECRET is required (or set DEV_MODE=true for a random one)"),
        };

        Ok(Self {
            database_url: var("DATABASE_URL").context("DATABASE_URL is required")?,
            db_max_connections: num("DB_MAX_CONNECTIONS", 8)?,
            bind: num("BIND", "0.0.0.0:8080".parse().unwrap())?,
            jwt_secret,
            access_ttl_min: num("ACCESS_TTL_MIN", 15)?,
            refresh_ttl_days: num("REFRESH_TTL_DAYS", 30)?,
            cors_origins: var("CORS_ORIGINS")
                .unwrap_or_else(|| DEFAULT_CORS.into())
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
            area: parse_bbox(&var("AREA").unwrap_or_else(|| DEFAULT_AREA.into()))?,
            ais_source,
            aisstream_api_key,
            ais_record_file: var("AIS_RECORD_FILE").map(PathBuf::from),
            replay_file,
            replay_speed: num("REPLAY_SPEED", 1.0)?,
            mock_backfill_hours: num("MOCK_BACKFILL_HOURS", 12)?,
            store_min_interval_s: num("STORE_MIN_INTERVAL_S", 60)?,
            radar_source,
            cdse_client_id,
            cdse_client_secret,
            radar_daily_limit: num("RADAR_DAILY_LIMIT", 150)?,
            mock_radar_interval_h: num("MOCK_RADAR_INTERVAL_H", 3)?,
            kineis_source,
            mqtt_port: num("KINEIS_MQTT_PORT", 8883)?,
            mqtt_host,
            mqtt_username: var("KINEIS_MQTT_USERNAME").unwrap_or_default(),
            mqtt_password: var("KINEIS_MQTT_PASSWORD").unwrap_or_else(|| "x".into()),
            mqtt_topics: var("KINEIS_MQTT_TOPICS").unwrap_or_else(|| "device/+/asset/+/feed".into()).split(',').map(|s| s.trim().to_string()).collect(),
            mqtt_client_id: var("KINEIS_MQTT_CLIENT_ID").unwrap_or_else(|| "carpathum-grid-server".into()),
            mqtt_tls: flag("KINEIS_MQTT_TLS", true),
            kineis_mock_interval_min: num("KINEIS_MOCK_INTERVAL_MIN", 20)?,
            gpsjam_source,
            gpsjam_base_url: var("GPSJAM_BASE_URL").unwrap_or_else(|| ingest::gpsjam::DEFAULT_BASE.into()),
            retention_raw_days: num("RETENTION_RAW_DAYS", 14)?,
            retention_ds_days: num("RETENTION_DS_DAYS", 180)?,
            downsample_min: num("DOWNSAMPLE_MIN", 15)?,
            db_max_size_mb: num("DB_MAX_SIZE_MB", 12_000)?,
        })
    }

    pub fn describe_ais(&self) -> String {
        match self.ais_source {
            AisSource::Aisstream => "aisstream.io".into(),
            AisSource::Mock => format!("mock (backfill {} h)", self.mock_backfill_hours),
            AisSource::Replay => format!("replay {}", self.replay_file.as_ref().map(|p| p.display().to_string()).unwrap_or_default()),
            AisSource::None => "none".into(),
        }
    }
}
