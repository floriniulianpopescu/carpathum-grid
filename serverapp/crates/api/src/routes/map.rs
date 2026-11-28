use axum::{
    extract::{Path, Query, State},
    Json,
};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use domain::{EventClass, EventKind, InterferenceCell, LivePosition, Mmsi, RadarCheck, RadarDetection, VesselEvent};
use serde::{Deserialize, Serialize};
use store::events::EventFilter;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use super::parse_bbox;
use crate::{
    auth::Principal,
    error::{ApiError, ApiResult},
    AppState,
};

#[derive(Deserialize, IntoParams)]
pub struct LiveQuery {
    /// `min_lon,min_lat,max_lon,max_lat`
    pub bbox: Option<String>,
    /// Only ships heard from in the last N minutes (default 60).
    pub max_age_min: Option<i64>,
    pub limit: Option<usize>,
}

/// Latest position and status of every ship in view (served from memory).
#[utoipa::path(get, operation_id = "list_live_positions", path = "/v1/map/live", tag = "map", security(("bearer" = [])), params(LiveQuery), responses((status = 200, body = Vec<LivePosition>)))]
pub async fn live(State(s): State<AppState>, _p: Principal, Query(q): Query<LiveQuery>) -> ApiResult<Json<Vec<LivePosition>>> {
    let bbox = parse_bbox(q.bbox.as_deref())?;
    let age = Duration::minutes(q.max_age_min.unwrap_or(60).clamp(1, 24 * 60));
    Ok(Json(s.live.in_bbox(bbox.as_ref(), age, q.limit.unwrap_or(20_000).clamp(1, 50_000))))
}

#[derive(Deserialize, IntoParams)]
pub struct EventsQuery {
    pub bbox: Option<String>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    pub kind: Option<EventKind>,
    pub class: Option<EventClass>,
    pub mmsi: Option<Mmsi>,
    pub limit: Option<i64>,
}

/// Anomalies in an area / time window, newest first.
#[utoipa::path(get, operation_id = "list_events", path = "/v1/events", tag = "map", security(("bearer" = [])), params(EventsQuery), responses((status = 200, body = Vec<VesselEvent>)))]
pub async fn events(State(s): State<AppState>, _p: Principal, Query(q): Query<EventsQuery>) -> ApiResult<Json<Vec<VesselEvent>>> {
    let to = q.to.unwrap_or_else(Utc::now);
    let from = q.from.unwrap_or(to - Duration::hours(24));
    Ok(Json(
        s.store
            .query_events(&EventFilter {
                mmsi: q.mmsi,
                bbox: parse_bbox(q.bbox.as_deref())?,
                from: Some(from),
                to: Some(to),
                kind: q.kind,
                class: q.class,
                limit: q.limit.unwrap_or(1000),
            })
            .await?,
    ))
}

#[utoipa::path(get, operation_id = "get_event", path = "/v1/events/{id}", tag = "map", security(("bearer" = [])), params(("id" = Uuid, Path)), responses((status = 200, body = VesselEvent)))]
pub async fn event(State(s): State<AppState>, _p: Principal, Path(id): Path<Uuid>) -> ApiResult<Json<VesselEvent>> {
    Ok(Json(s.store.get_event(id).await?.ok_or(ApiError::NotFound)?))
}

#[derive(Deserialize, IntoParams)]
pub struct InterferenceQuery {
    /// Day (UTC). Default: latest available.
    pub day: Option<NaiveDate>,
    pub bbox: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct InterferenceLayer {
    pub day: Option<NaiveDate>,
    pub cells: Vec<InterferenceCell>,
}

/// GPSJam interference cells (H3 res 4) with outlines ready to draw.
#[utoipa::path(get, operation_id = "get_interference", path = "/v1/interference", tag = "map", security(("bearer" = [])), params(InterferenceQuery), responses((status = 200, body = InterferenceLayer)))]
pub async fn interference(State(s): State<AppState>, _p: Principal, Query(q): Query<InterferenceQuery>) -> ApiResult<Json<InterferenceLayer>> {
    let day = match q.day {
        Some(d) => Some(d),
        None => s.store.gpsjam_latest_day().await?,
    };
    let Some(day) = day else { return Ok(Json(InterferenceLayer { day: None, cells: vec![] })) };
    let bbox = parse_bbox(q.bbox.as_deref())?.unwrap_or(s.info.area);
    let rows = s.store.gpsjam_cells(day, &bbox).await?;
    let cells = rows
        .into_iter()
        .filter_map(|(h3, good, bad, pct_bad)| {
            let cell = h3o::CellIndex::try_from(h3 as u64).ok()?;
            let boundary = cell.boundary().iter().map(|ll| [ll.lng(), ll.lat()]).collect();
            Some(InterferenceCell { day, h3: cell.to_string(), good, bad, pct_bad, boundary })
        })
        .collect();
    Ok(Json(InterferenceLayer { day: Some(day), cells }))
}

#[derive(Deserialize, IntoParams)]
pub struct DetectionsQuery {
    pub bbox: Option<String>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    /// Only targets without a matching AIS ship ("dark").
    pub unmatched: Option<bool>,
    pub limit: Option<i64>,
}

#[derive(Serialize, ToSchema)]
pub struct DetectionAt {
    pub acquired_at: DateTime<Utc>,
    #[serde(flatten)]
    pub detection: RadarDetection,
}

/// Sentinel-1 vessel detections.
#[utoipa::path(get, operation_id = "list_radar_detections", path = "/v1/radar/detections", tag = "map", security(("bearer" = [])), params(DetectionsQuery), responses((status = 200, body = Vec<DetectionAt>)))]
pub async fn detections(State(s): State<AppState>, _p: Principal, Query(q): Query<DetectionsQuery>) -> ApiResult<Json<Vec<DetectionAt>>> {
    let to = q.to.unwrap_or_else(Utc::now);
    let from = q.from.unwrap_or(to - Duration::days(7));
    let bbox = parse_bbox(q.bbox.as_deref())?.unwrap_or(s.info.area);
    let rows = s.store.radar_detections(&bbox, from, to, q.unmatched.unwrap_or(false), q.limit.unwrap_or(2000)).await?;
    Ok(Json(rows.into_iter().map(|(acquired_at, detection)| DetectionAt { acquired_at, detection }).collect()))
}

#[utoipa::path(get, operation_id = "get_radar_check", path = "/v1/radar/checks/{id}", tag = "map", security(("bearer" = [])), params(("id" = Uuid, Path)), responses((status = 200, body = RadarCheck)))]
pub async fn radar_check(State(s): State<AppState>, _p: Principal, Path(id): Path<Uuid>) -> ApiResult<Json<RadarCheck>> {
    Ok(Json(s.store.radar_check(id).await?.ok_or(ApiError::NotFound)?))
}
