use std::sync::Arc;

use chrono::{DateTime, Utc};
use domain::{BBox, WsEvent};
use engine::Rules;
use jsonwebtoken::{DecodingKey, EncodingKey};
use parking_lot::RwLock;
use store::Store;
use tokio::sync::{broadcast, mpsc};
use uuid::Uuid;

use crate::live::Live;

/// Background work the API can request.
#[derive(Debug, Clone)]
pub enum RadarJob {
    /// Radar check around a suspicious event.
    Event(Uuid),
    /// Radar check around a tripwire alert (looking for dark vessels).
    Tripwire(Uuid),
}

#[derive(Clone)]
pub struct Jobs {
    pub reports: mpsc::Sender<Uuid>,
    pub radar: mpsc::Sender<RadarJob>,
    pub ingest: ingest::Tx,
}

pub struct AuthConfig {
    pub encoding: EncodingKey,
    pub decoding: DecodingKey,
    pub access_ttl: chrono::Duration,
    pub refresh_ttl: chrono::Duration,
}

impl AuthConfig {
    pub fn new(secret: &[u8], access_ttl: chrono::Duration, refresh_ttl: chrono::Duration) -> Self {
        Self { encoding: EncodingKey::from_secret(secret), decoding: DecodingKey::from_secret(secret), access_ttl, refresh_ttl }
    }
}

pub struct ServerInfo {
    pub version: &'static str,
    pub started_at: DateTime<Utc>,
    pub area: BBox,
    pub ais_source: String,
    pub radar_source: String,
    pub kineis_source: String,
    pub gpsjam_source: String,
}

#[derive(Clone)]
pub struct AppState {
    pub store: Store,
    pub live: Arc<Live>,
    pub bus: broadcast::Sender<Arc<WsEvent>>,
    pub jobs: Jobs,
    pub rules: Arc<RwLock<Rules>>,
    pub auth: Arc<AuthConfig>,
    pub info: Arc<ServerInfo>,
}

impl AppState {
    pub fn publish(&self, ev: WsEvent) {
        let _ = self.bus.send(Arc::new(ev));
    }

    pub fn rules(&self) -> Rules {
        self.rules.read().clone()
    }
}
