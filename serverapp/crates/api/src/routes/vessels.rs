use axum::{
    extract::{Path, Query, State},
    Json,
};
use chrono::{DateTime, Duration, Utc};
use domain::{LivePosition, Mmsi, TrackPoint, Vessel, VesselEvent, VesselHistory};
use serde::{Deserialize, Serialize};
use store::events::EventFilter;
use utoipa::{IntoParams, ToSchema};

use crate::{
    auth::Principal,
    error::{ApiError, ApiResult},
    AppState,
};

#[derive(Deserialize, IntoParams)]
pub struct SearchQuery {
    /// MMSI, IMO or part of the name.
    pub q: String,
    pub limit: Option<i64>,
}

/// Find vessels by MMSI, IMO or name.
#[utoipa::path(get, operation_id = "search_vessels", path = "/v1/vessels", tag = "vessels", security(("bearer" = [])), params(SearchQuery), responses((status = 200, body = Vec<Vessel>)))]
pub async fn search(State(s): State<AppState>, _p: Principal, Query(q): Query<SearchQuery>) -> ApiResult<Json<Vec<Vessel>>> {
    if q.q.trim().len() < 2 {
        return Err(ApiError::BadRequest("q must have at least 2 characters".into()));
    }
    Ok(Json(s.store.search_vessels(&q.q, q.limit.unwrap_or(20).clamp(1, 100)).await?))
}

#[derive(Serialize, ToSchema)]
pub struct VesselDetail {
    #[serde(flatten)]
    pub vessel: Vessel,
    /// Latest live position, if seen recently.
    pub live: Option<LivePosition>,
}

#[utoipa::path(get, operation_id = "get_vessel", path = "/v1/vessels/{mmsi}", tag = "vessels", security(("bearer" = [])), params(("mmsi" = i64, Path)), responses((status = 200, body = VesselDetail)))]
pub async fn get(State(s): State<AppState>, _p: Principal, Path(mmsi): Path<Mmsi>) -> ApiResult<Json<VesselDetail>> {
    let vessel = s.store.vessel(mmsi).await?.ok_or(ApiError::NotFound)?;
    Ok(Json(VesselDetail { vessel, live: s.live.get(mmsi) }))
}

#[derive(Deserialize, IntoParams)]
pub struct WindowQuery {
    /// Default: 24 h before `to` (track) or 90 days (events).
    pub from: Option<DateTime<Utc>>,
    /// Default: now.
    pub to: Option<DateTime<Utc>>,
    /// Thin the track to at most this many points (default 2000).
    pub max_points: Option<usize>,
}

fn window(q: &WindowQuery, default: Duration, max: Duration) -> ApiResult<(DateTime<Utc>, DateTime<Utc>)> {
    let to = q.to.unwrap_or_else(Utc::now);
    let from = q.from.unwrap_or(to - default);
    if from >= to {
        return Err(ApiError::BadRequest("from must be before to".into()));
    }
    if to - from > max {
        return Err(ApiError::BadRequest(format!("window can be at most {} days", max.num_days())));
    }
    Ok((from, to))
}

#[utoipa::path(get, operation_id = "get_vessel_track", path = "/v1/vessels/{mmsi}/track", tag = "vessels", security(("bearer" = [])), params(("mmsi" = i64, Path), WindowQuery),
    responses((status = 200, body = Vec<TrackPoint>)))]
pub async fn track(State(s): State<AppState>, _p: Principal, Path(mmsi): Path<Mmsi>, Query(q): Query<WindowQuery>) -> ApiResult<Json<Vec<TrackPoint>>> {
    let (from, to) = window(&q, Duration::hours(24), Duration::days(366))?;
    Ok(Json(s.store.track(mmsi, from, to, q.max_points.unwrap_or(2000).clamp(10, 20_000)).await?))
}

/// The vessel's anomaly timeline.
#[utoipa::path(get, operation_id = "list_vessel_events", path = "/v1/vessels/{mmsi}/events", tag = "vessels", security(("bearer" = [])), params(("mmsi" = i64, Path), WindowQuery),
    responses((status = 200, body = Vec<VesselEvent>)))]
pub async fn events(State(s): State<AppState>, _p: Principal, Path(mmsi): Path<Mmsi>, Query(q): Query<WindowQuery>) -> ApiResult<Json<Vec<VesselEvent>>> {
    let (from, to) = window(&q, Duration::days(90), Duration::days(366))?;
    Ok(Json(s.store.query_events(&EventFilter { mmsi: Some(mmsi), from: Some(from), to: Some(to), limit: 2000, ..Default::default() }).await?))
}

/// Lifetime record: how often dark, jammed or suspicious, and where.
#[utoipa::path(get, operation_id = "get_vessel_history", path = "/v1/vessels/{mmsi}/history", tag = "vessels", security(("bearer" = [])), params(("mmsi" = i64, Path)),
    responses((status = 200, body = VesselHistory)))]
pub async fn history(State(s): State<AppState>, _p: Principal, Path(mmsi): Path<Mmsi>) -> ApiResult<Json<VesselHistory>> {
    Ok(Json(s.store.vessel_history(mmsi).await?))
}
