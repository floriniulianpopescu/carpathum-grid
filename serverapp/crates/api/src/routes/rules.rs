use axum::{extract::State, Json};
use domain::Role;
use engine::Rules;
use serde::Serialize;
use serde_json::{json, Value};
use utoipa::ToSchema;

use crate::{
    auth::Principal,
    error::{ApiError, ApiResult},
    AppState,
};

/// Current engine thresholds and scoring weights.
#[utoipa::path(get, operation_id = "get_rules", path = "/v1/rules", tag = "rules", security(("bearer" = [])), responses((status = 200, body = Object)))]
pub async fn get(State(s): State<AppState>, p: Principal) -> ApiResult<Json<Rules>> {
    p.require(Role::Admin)?;
    Ok(Json(s.rules()))
}

/// Replace rules (superadmin). Missing fields fall back to defaults.
#[utoipa::path(put, operation_id = "put_rules", path = "/v1/rules", tag = "rules", security(("bearer" = [])), request_body = Object, responses((status = 200, body = Object)))]
pub async fn put(State(s): State<AppState>, p: Principal, Json(v): Json<Value>) -> ApiResult<Json<Rules>> {
    p.require(Role::Superadmin)?;
    let rules: Rules = serde_json::from_value(v).map_err(|e| ApiError::BadRequest(format!("invalid rules: {e}")))?;
    if rules.liar_ratio >= rules.jammed_ratio || rules.min_neighbours < 1 || rules.neighbour_radius_km <= 0.0 {
        return Err(ApiError::BadRequest("need liar_ratio < jammed_ratio, min_neighbours >= 1, neighbour_radius_km > 0".into()));
    }
    s.store.save_rules(&rules, p.user_id).await?;
    *s.rules.write() = rules.clone();
    s.store.audit(Some(p.org_id), p.user_id, None, "rules.update", None, json!(rules)).await;
    Ok(Json(rules))
}

#[derive(Serialize, ToSchema)]
pub struct OutcomeStat {
    pub verdict: String,
    pub clear: i64,
    pub violation: i64,
    /// violation / (clear + violation)
    pub precision: f64,
}

/// How verdicts held up against inspection outcomes; the input for tuning.
#[utoipa::path(get, operation_id = "get_rule_outcomes", path = "/v1/rules/outcomes", tag = "rules", security(("bearer" = [])), responses((status = 200, body = Vec<OutcomeStat>)))]
pub async fn outcomes(State(s): State<AppState>, p: Principal) -> ApiResult<Json<Vec<OutcomeStat>>> {
    p.require(Role::Admin)?;
    Ok(Json(
        s.store
            .outcome_stats()
            .await?
            .into_iter()
            .map(|(verdict, clear, violation)| OutcomeStat {
                precision: if clear + violation > 0 { violation as f64 / (clear + violation) as f64 } else { 0.0 },
                verdict,
                clear,
                violation,
            })
            .collect(),
    ))
}
