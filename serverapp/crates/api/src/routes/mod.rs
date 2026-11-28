pub mod admin;
pub mod auth;
pub mod health;
pub mod map;
pub mod reports;
pub mod rules;
pub mod tripwires;
pub mod vessels;

use axum::{
    routing::{get, patch, post, put},
    Router,
};
use domain::BBox;

use crate::{
    error::{ApiError, ApiResult},
    ws, AppState,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health::health))
        .route("/v1/status", get(health::status))
        // auth
        .route("/v1/auth/login", post(auth::login))
        .route("/v1/auth/refresh", post(auth::refresh))
        .route("/v1/auth/logout", post(auth::logout))
        .route("/v1/auth/me", get(auth::me))
        // org administration
        .route("/v1/users", get(admin::list_users).post(admin::create_user))
        .route("/v1/users/{id}", patch(admin::update_user).delete(admin::delete_user))
        .route("/v1/api-keys", get(admin::list_keys).post(admin::create_key))
        .route("/v1/api-keys/{id}", axum::routing::delete(admin::revoke_key))
        .route("/v1/orgs", get(admin::list_orgs).post(admin::create_org))
        // vessels
        .route("/v1/vessels", get(vessels::search))
        .route("/v1/vessels/{mmsi}", get(vessels::get))
        .route("/v1/vessels/{mmsi}/track", get(vessels::track))
        .route("/v1/vessels/{mmsi}/events", get(vessels::events))
        .route("/v1/vessels/{mmsi}/history", get(vessels::history))
        // map layers
        .route("/v1/map/live", get(map::live))
        .route("/v1/events", get(map::events))
        .route("/v1/events/{id}", get(map::event))
        .route("/v1/interference", get(map::interference))
        .route("/v1/radar/detections", get(map::detections))
        .route("/v1/radar/checks/{id}", get(map::radar_check))
        // reports
        .route("/v1/reports", get(reports::list).post(reports::create))
        .route("/v1/reports/{id}", get(reports::get))
        .route("/v1/reports/{id}/outcome", post(reports::outcome))
        // Kinéis tripwires and cases (public sector)
        .route("/v1/tripwires", get(tripwires::list))
        .route("/v1/tripwires/simulation", get(tripwires::get_simulation).put(tripwires::set_simulation))
        .route("/v1/tripwires/{node_id}", put(tripwires::upsert))
        .route("/v1/tripwires/alerts", get(tripwires::alerts))
        .route("/v1/tripwires/messages", post(tripwires::inject))
        .route("/v1/cases", get(tripwires::cases))
        .route("/v1/cases/{id}", get(tripwires::case).patch(tripwires::update_case))
        .route("/v1/cases/{id}/outcome", post(tripwires::case_outcome))
        // rule tuning
        .route("/v1/rules", get(rules::get).put(rules::put))
        .route("/v1/rules/outcomes", get(rules::outcomes))
        // real time
        .route("/v1/ws", get(ws::handler))
}

/// `min_lon,min_lat,max_lon,max_lat`
pub fn parse_bbox(s: Option<&str>) -> ApiResult<Option<BBox>> {
    let Some(s) = s.filter(|s| !s.is_empty()) else { return Ok(None) };
    let v: Vec<f64> = s.split(',').map(|x| x.trim().parse::<f64>()).collect::<Result<_, _>>().map_err(|_| bad_bbox())?;
    let [min_lon, min_lat, max_lon, max_lat] = v[..] else { return Err(bad_bbox()) };
    if min_lon >= max_lon || min_lat >= max_lat || !(-90.0..=90.0).contains(&min_lat) || !(-90.0..=90.0).contains(&max_lat) {
        return Err(bad_bbox());
    }
    Ok(Some(BBox { min_lon, min_lat, max_lon, max_lat }))
}

fn bad_bbox() -> ApiError {
    ApiError::BadRequest("bbox must be min_lon,min_lat,max_lon,max_lat".into())
}
