use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Duration, Utc};
use domain::{Mmsi, Outcome, Report, Role};
use serde::Deserialize;
use serde_json::json;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    auth::Principal,
    error::{ApiError, ApiResult},
    AppState,
};

#[derive(Deserialize, ToSchema)]
pub struct CreateReport {
    pub mmsi: Mmsi,
    /// Voyage start. Default: 90 days before `to`.
    pub from: Option<DateTime<Utc>>,
    /// Voyage end. Default: now.
    pub to: Option<DateTime<Utc>>,
}

/// Order a voyage screening report. Returns immediately with `status: pending`;
/// a `report_ready` WebSocket event follows (or poll `GET /v1/reports/{id}`).
#[utoipa::path(post, operation_id = "create_report", path = "/v1/reports", tag = "reports", security(("bearer" = [])), request_body = CreateReport,
    responses((status = 202, body = Report), (status = 503, body = crate::error::ErrorBody)))]
pub async fn create(State(s): State<AppState>, p: Principal, Json(req): Json<CreateReport>) -> ApiResult<(StatusCode, Json<Report>)> {
    p.require(Role::Analyst)?;
    if !(100_000_000..=999_999_999).contains(&req.mmsi) {
        return Err(ApiError::BadRequest("mmsi must have 9 digits".into()));
    }
    let to = req.to.unwrap_or_else(Utc::now).min(Utc::now());
    let from = req.from.unwrap_or(to - Duration::days(90));
    if from >= to || to - from > Duration::days(366) {
        return Err(ApiError::BadRequest("window must be positive and at most 366 days".into()));
    }
    let report = s.store.create_report(p.org_id, p.user_id, req.mmsi, from, to).await?;
    if s.jobs.reports.try_send(report.id).is_err() {
        s.store.fail_report(report.id, "report queue full").await?;
        return Err(ApiError::Unavailable);
    }
    s.store.audit(Some(p.org_id), p.user_id, p.api_key_id, "report.create", Some(&report.id.to_string()), json!({"mmsi": req.mmsi})).await;
    Ok((StatusCode::ACCEPTED, Json(report)))
}

#[derive(Deserialize, IntoParams)]
pub struct ListQuery {
    pub mmsi: Option<Mmsi>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

/// Your organisation's reports, newest first (without evidence).
#[utoipa::path(get, operation_id = "list_reports", path = "/v1/reports", tag = "reports", security(("bearer" = [])), params(ListQuery), responses((status = 200, body = Vec<Report>)))]
pub async fn list(State(s): State<AppState>, p: Principal, Query(q): Query<ListQuery>) -> ApiResult<Json<Vec<Report>>> {
    Ok(Json(s.store.reports(p.org_scope(), q.mmsi, q.limit.unwrap_or(50), q.offset.unwrap_or(0)).await?))
}

/// A full report with evidence.
#[utoipa::path(get, operation_id = "get_report", path = "/v1/reports/{id}", tag = "reports", security(("bearer" = [])), params(("id" = Uuid, Path)), responses((status = 200, body = Report)))]
pub async fn get(State(s): State<AppState>, p: Principal, Path(id): Path<Uuid>) -> ApiResult<Json<Report>> {
    Ok(Json(s.store.report(p.org_scope(), id).await?.ok_or(ApiError::NotFound)?))
}

#[derive(Deserialize, ToSchema)]
pub struct OutcomeRequest {
    pub outcome: Outcome,
    pub note: Option<String>,
}

/// Record the decision outcome; it feeds rule tuning.
#[utoipa::path(post, operation_id = "set_report_outcome", path = "/v1/reports/{id}/outcome", tag = "reports", security(("bearer" = [])), params(("id" = Uuid, Path)),
    request_body = OutcomeRequest, responses((status = 200, body = Report)))]
pub async fn outcome(State(s): State<AppState>, p: Principal, Path(id): Path<Uuid>, Json(req): Json<OutcomeRequest>) -> ApiResult<Json<Report>> {
    p.require(Role::Analyst)?;
    let by = p.user()?;
    if !s.store.set_report_outcome(p.org_scope(), id, req.outcome, req.note.as_deref(), by).await? {
        return Err(ApiError::NotFound);
    }
    s.store.audit(Some(p.org_id), Some(by), None, "report.outcome", Some(&id.to_string()), json!({"outcome": req.outcome})).await;
    Ok(Json(s.store.report(p.org_scope(), id).await?.ok_or(ApiError::NotFound)?))
}
