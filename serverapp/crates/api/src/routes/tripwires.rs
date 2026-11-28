use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use base64::Engine;
use chrono::{DateTime, Utc};
use domain::{Case, CaseStatus, Outcome, Role, Tripwire, TripwireAlert, WsEvent};
use serde::Deserialize;
use serde_json::json;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Principal,
    error::{ApiError, ApiResult},
    AppState,
};

/// Registered Kinéis tripwire units.
#[utoipa::path(get, operation_id = "list_tripwires", path = "/v1/tripwires", tag = "tripwires", security(("bearer" = [])), responses((status = 200, body = Vec<Tripwire>)))]
pub async fn list(State(s): State<AppState>, p: Principal) -> ApiResult<Json<Vec<Tripwire>>> {
    p.require_public()?;
    Ok(Json(s.store.tripwires().await?))
}

#[derive(Deserialize, ToSchema)]
pub struct UpsertTripwire {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    #[serde(default = "yes")]
    pub active: bool,
}

fn yes() -> bool {
    true
}

/// Register or move a tripwire. The node id is the one in the payload (bytes 17–18).
#[utoipa::path(put, operation_id = "upsert_tripwire", path = "/v1/tripwires/{node_id}", tag = "tripwires", security(("bearer" = [])), params(("node_id" = i32, Path)),
    request_body = UpsertTripwire, responses((status = 200, body = Tripwire)))]
pub async fn upsert(State(s): State<AppState>, p: Principal, Path(node_id): Path<i32>, Json(req): Json<UpsertTripwire>) -> ApiResult<Json<Tripwire>> {
    p.require_public()?;
    p.require(Role::Admin)?;
    if !(0..=65535).contains(&node_id) || !(-90.0..=90.0).contains(&req.lat) || !(-180.0..=180.0).contains(&req.lon) {
        return Err(ApiError::BadRequest("invalid node id or coordinates".into()));
    }
    let t = s.store.upsert_tripwire(node_id, req.name.trim(), req.lat, req.lon, req.active).await?;
    s.store.audit(Some(p.org_id), p.user_id, p.api_key_id, "tripwire.upsert", Some(&node_id.to_string()), json!({"lat": req.lat, "lon": req.lon})).await;
    Ok(Json(t))
}

#[derive(Deserialize, IntoParams)]
pub struct AlertsQuery {
    pub since: Option<DateTime<Utc>>,
    pub limit: Option<i64>,
}

#[utoipa::path(get, operation_id = "list_tripwire_alerts", path = "/v1/tripwires/alerts", tag = "tripwires", security(("bearer" = [])), params(AlertsQuery), responses((status = 200, body = Vec<TripwireAlert>)))]
pub async fn alerts(State(s): State<AppState>, p: Principal, Query(q): Query<AlertsQuery>) -> ApiResult<Json<Vec<TripwireAlert>>> {
    p.require_public()?;
    Ok(Json(s.store.alerts(q.since, q.limit.unwrap_or(200)).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct InjectMessage {
    /// 23-byte payload as hex (46 chars) ...
    pub hex: Option<String>,
    /// ... or as base64.
    pub base64: Option<String>,
}

/// Push a raw Kinéis payload into the pipeline: for platform webhooks or manual
/// testing when MQTT is unavailable.
#[utoipa::path(post, operation_id = "inject_tripwire_message", path = "/v1/tripwires/messages", tag = "tripwires", security(("bearer" = [])), request_body = InjectMessage, responses((status = 202)))]
pub async fn inject(State(s): State<AppState>, p: Principal, Json(req): Json<InjectMessage>) -> ApiResult<StatusCode> {
    p.require_public()?;
    p.require(Role::Analyst)?;
    let raw = match (req.hex, req.base64) {
        (Some(h), _) => hex_decode(&h)?,
        (None, Some(b)) => base64::engine::general_purpose::STANDARD.decode(b.trim()).map_err(|_| ApiError::BadRequest("invalid base64".into()))?,
        _ => return Err(ApiError::BadRequest("send hex or base64".into())),
    };
    kineis_codec::TripwirePayload::decode(&raw).map_err(|e| ApiError::BadRequest(e.to_string()))?;
    s.jobs.ingest.send(ingest::IngestMsg::Tripwire { raw, received_at: Utc::now() }).await.map_err(|_| ApiError::Unavailable)?;
    Ok(StatusCode::ACCEPTED)
}

fn hex_decode(s: &str) -> ApiResult<Vec<u8>> {
    let clean: String = s.trim().trim_start_matches("0x").chars().filter(|c| !c.is_whitespace()).collect();
    if !clean.len().is_multiple_of(2) {
        return Err(ApiError::BadRequest("invalid hex".into()));
    }
    (0..clean.len()).step_by(2).map(|i| u8::from_str_radix(&clean[i..i + 2], 16).map_err(|_| ApiError::BadRequest("invalid hex".into()))).collect()
}

// ───────────── cases ─────────────

#[derive(Deserialize, IntoParams)]
pub struct CasesQuery {
    pub status: Option<CaseStatus>,
    pub limit: Option<i64>,
}

/// Cases linking tripwire alerts with dark radar targets.
#[utoipa::path(get, operation_id = "list_cases", path = "/v1/cases", tag = "cases", security(("bearer" = [])), params(CasesQuery), responses((status = 200, body = Vec<Case>)))]
pub async fn cases(State(s): State<AppState>, p: Principal, Query(q): Query<CasesQuery>) -> ApiResult<Json<Vec<Case>>> {
    p.require_public()?;
    Ok(Json(s.store.cases(q.status, q.limit.unwrap_or(100)).await?))
}

#[utoipa::path(get, operation_id = "get_case", path = "/v1/cases/{id}", tag = "cases", security(("bearer" = [])), params(("id" = Uuid, Path)), responses((status = 200, body = Case)))]
pub async fn case(State(s): State<AppState>, p: Principal, Path(id): Path<Uuid>) -> ApiResult<Json<Case>> {
    p.require_public()?;
    Ok(Json(s.store.case(id).await?.ok_or(ApiError::NotFound)?))
}

#[derive(Deserialize, ToSchema)]
pub struct UpdateCase {
    pub status: Option<CaseStatus>,
    /// Assign to a user (patrol); `null` to unassign. Omit to leave unchanged.
    #[serde(default, with = "double_option")]
    #[schema(value_type = Option<Uuid>)]
    pub assigned_to: Option<Option<Uuid>>,
}

mod double_option {
    use serde::{Deserialize, Deserializer};
    pub fn deserialize<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
        Option::<T>::deserialize(d).map(Some)
    }
}

/// Assign a case to a patrol or change its status.
#[utoipa::path(patch, operation_id = "update_case", path = "/v1/cases/{id}", tag = "cases", security(("bearer" = [])), params(("id" = Uuid, Path)), request_body = UpdateCase,
    responses((status = 200, body = Case)))]
pub async fn update_case(State(s): State<AppState>, p: Principal, Path(id): Path<Uuid>, Json(req): Json<UpdateCase>) -> ApiResult<Json<Case>> {
    p.require_public()?;
    p.require(Role::Analyst)?;
    let status = match (req.status, &req.assigned_to) {
        (Some(st), _) => Some(st),
        (None, Some(Some(_))) => Some(CaseStatus::Assigned),
        _ => None,
    };
    let c = s.store.update_case(id, status, req.assigned_to).await?.ok_or(ApiError::NotFound)?;
    s.store
        .audit(Some(p.org_id), p.user_id, p.api_key_id, "case.update", Some(&id.to_string()), json!({"status": c.status, "assigned_to": c.assigned_to}))
        .await;
    s.publish(WsEvent::CaseUpdated(c.clone()));
    Ok(Json(c))
}

#[derive(Deserialize, ToSchema)]
pub struct CaseOutcome {
    pub outcome: Outcome,
    pub note: Option<String>,
}

/// Mark the inspection result ("clear" or "violation") and close the case.
#[utoipa::path(post, operation_id = "set_case_outcome", path = "/v1/cases/{id}/outcome", tag = "cases", security(("bearer" = [])), params(("id" = Uuid, Path)), request_body = CaseOutcome,
    responses((status = 200, body = Case)))]
pub async fn case_outcome(State(s): State<AppState>, p: Principal, Path(id): Path<Uuid>, Json(req): Json<CaseOutcome>) -> ApiResult<Json<Case>> {
    p.require_public()?;
    p.require(Role::Analyst)?;
    let by = p.user()?;
    let c = s.store.case_outcome(id, req.outcome, req.note.as_deref(), by).await?.ok_or(ApiError::NotFound)?;
    s.store.audit(Some(p.org_id), Some(by), None, "case.outcome", Some(&id.to_string()), json!({"outcome": req.outcome})).await;
    s.publish(WsEvent::CaseUpdated(c.clone()));
    Ok(Json(c))
}
