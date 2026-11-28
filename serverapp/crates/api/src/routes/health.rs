use axum::{extract::State, Json};
use chrono::{DateTime, Utc};
use serde::Serialize;
use utoipa::ToSchema;

use crate::{auth::Principal, error::ApiResult, live::Counters, AppState};

#[derive(Serialize, ToSchema)]
pub struct Health {
    pub status: &'static str,
    pub version: &'static str,
    pub database: bool,
}

/// Liveness + database check (no auth).
#[utoipa::path(get, operation_id = "health", path = "/health", tag = "system", responses((status = 200, body = Health)))]
pub async fn health(State(s): State<AppState>) -> Json<Health> {
    let db = s.store.ping().await.is_ok();
    Json(Health { status: if db { "ok" } else { "degraded" }, version: s.info.version, database: db })
}

#[derive(Serialize, ToSchema)]
pub struct Sources {
    pub ais: String,
    pub radar: String,
    pub kineis: String,
    pub gpsjam: String,
}

#[derive(Serialize, ToSchema)]
pub struct Status {
    pub version: &'static str,
    pub started_at: DateTime<Utc>,
    pub sources: Sources,
    pub area: domain::BBox,
    pub tracked_vessels: usize,
    pub messages: u64,
    pub positions_stored: u64,
    pub events: u64,
    pub tripwire_messages: u64,
    pub radar_requests: u64,
    pub db_size_mb: i64,
}

/// Ingestion counters and data sources.
#[utoipa::path(get, operation_id = "get_status", path = "/v1/status", tag = "system", security(("bearer" = [])), responses((status = 200, body = Status)))]
pub async fn status(State(s): State<AppState>, _p: Principal) -> ApiResult<Json<Status>> {
    let c = &s.live.counters;
    Ok(Json(Status {
        version: s.info.version,
        started_at: s.info.started_at,
        sources: Sources {
            ais: s.info.ais_source.clone(),
            radar: s.info.radar_source.clone(),
            kineis: match (s.tripwire_sim.available, s.tripwire_sim.is_enabled()) {
                (true, true) => "mock (simulation on)".into(),
                (true, false) => "mock (simulation off)".into(),
                _ => s.info.kineis_source.clone(),
            },
            gpsjam: s.info.gpsjam_source.clone(),
        },
        area: s.info.area,
        tracked_vessels: s.live.tracked(),
        messages: Counters::get(&c.messages),
        positions_stored: Counters::get(&c.positions_stored),
        events: Counters::get(&c.events),
        tripwire_messages: Counters::get(&c.tripwire_messages),
        radar_requests: Counters::get(&c.radar_requests),
        db_size_mb: s.store.db_size_bytes().await? / 1_048_576,
    }))
}
