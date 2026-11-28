//! HTTP + WebSocket API. Everything under `/v1` is authenticated with either a
//! user JWT or an organisation API key.

pub mod auth;
pub mod error;
pub mod live;
pub mod openapi;
pub mod routes;
pub mod state;
pub mod ws;

use std::time::Duration;

use axum::{
    http::{header, HeaderValue, Method},
    Router,
};
use tower_http::{
    compression::CompressionLayer,
    cors::{AllowOrigin, CorsLayer},
    limit::RequestBodyLimitLayer,
    timeout::TimeoutLayer,
    trace::TraceLayer,
};

pub use state::{AppState, AuthConfig, Jobs, RadarJob, ServerInfo, TripwireSimulation};

pub fn router(state: AppState, cors_origins: &[String]) -> Router {
    let origins: Vec<HeaderValue> = cors_origins.iter().filter_map(|o| o.parse().ok()).collect();
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list(origins))
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::PATCH, Method::DELETE, Method::OPTIONS])
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE, header::HeaderName::from_static("x-api-key")])
        .max_age(Duration::from_secs(3600));

    Router::new()
        .merge(routes::router())
        .merge(openapi::router())
        .with_state(state)
        .layer(CompressionLayer::new())
        .layer(RequestBodyLimitLayer::new(1024 * 1024))
        .layer(TimeoutLayer::with_status_code(axum::http::StatusCode::REQUEST_TIMEOUT, Duration::from_secs(30)))
        .layer(cors)
        .layer(TraceLayer::new_for_http())
}
