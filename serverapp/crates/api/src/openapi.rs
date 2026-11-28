use std::sync::OnceLock;

use axum::{
    http::header,
    response::{Html, IntoResponse},
    routing::get,
    Json, Router,
};
use utoipa::{
    openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme},
    Modify, OpenApi,
};

use crate::{routes::*, AppState};

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Carpathum Grid API",
        description = "Tells GPS-jamming victims from sanctions evaders in the Black Sea, with Copernicus Sentinel-1 evidence.\n\n\
                       Authenticate with `Authorization: Bearer <access token>` (from `/v1/auth/login`) or `Bearer cgk_…` / `X-API-Key: cgk_…` (organisation API key).\n\n\
                       Real-time events: WebSocket `/v1/ws?token=…`.",
        version = env!("CARGO_PKG_VERSION"),
        license(name = "EUPL-1.2")
    ),
    paths(
        health::health, health::status,
        auth::login, auth::refresh, auth::logout, auth::me,
        admin::list_users, admin::create_user, admin::update_user, admin::delete_user,
        admin::list_keys, admin::create_key, admin::revoke_key, admin::list_orgs, admin::create_org,
        vessels::search, vessels::get, vessels::track, vessels::events, vessels::history,
        map::live, map::events, map::event, map::interference, map::detections, map::radar_check,
        reports::create, reports::list, reports::get, reports::outcome,
        tripwires::list, tripwires::upsert, tripwires::alerts, tripwires::inject, tripwires::get_simulation, tripwires::set_simulation,
        tripwires::cases, tripwires::case, tripwires::update_case, tripwires::case_outcome,
        rules::get, rules::put, rules::outcomes,
    ),
    components(schemas(domain::WsEvent)),
    modifiers(&Security),
    tags(
        (name = "system"), (name = "auth"), (name = "admin", description = "Users, API keys, organisations"),
        (name = "vessels"), (name = "map", description = "Live positions, anomalies, interference, radar"),
        (name = "reports", description = "Per-voyage screening reports"),
        (name = "tripwires", description = "Kinéis riverbank tripwires (public sector)"),
        (name = "cases", description = "Linked tripwire + radar cases (public sector)"),
        (name = "rules", description = "Engine thresholds and tuning"),
    )
)]
pub struct ApiDoc;

struct Security;

impl Modify for Security {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let c = openapi.components.get_or_insert_with(Default::default);
        c.add_security_scheme("bearer", SecurityScheme::Http(HttpBuilder::new().scheme(HttpAuthScheme::Bearer).bearer_format("JWT or cgk_ API key").build()));
    }
}

pub fn spec() -> &'static utoipa::openapi::OpenApi {
    static SPEC: OnceLock<utoipa::openapi::OpenApi> = OnceLock::new();
    SPEC.get_or_init(ApiDoc::openapi)
}

/// Interactive docs (Scalar). The bundle version is pinned: unpinned "latest"
/// changed its embedding API and rendered a blank page.
const DOCS_HTML: &str = r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Carpathum Grid API</title>
</head>
<body>
  <div id="app"></div>
  <noscript>Enable JavaScript to view the API reference, or read <a href="/openapi.json">/openapi.json</a>.</noscript>
  <script src="https://cdn.jsdelivr.net/npm/@scalar/api-reference@1.70.0/dist/browser/standalone.js"></script>
  <script>
    Scalar.createApiReference('#app', { url: '/openapi.json', persistAuth: true });
  </script>
</body>
</html>"#;

async fn docs() -> impl IntoResponse {
    ([(header::CACHE_CONTROL, "no-cache")], Html(DOCS_HTML))
}

pub fn router() -> Router<AppState> {
    Router::new().route("/openapi.json", get(|| async { Json(spec().clone()) })).route("/docs", get(docs))
}
