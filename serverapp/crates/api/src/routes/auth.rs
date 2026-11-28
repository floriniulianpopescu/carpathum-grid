use axum::{extract::State, http::StatusCode, Json};
use chrono::Utc;
use domain::{OrgKind, Role};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::{self, Principal},
    error::{ApiError, ApiResult},
    AppState,
};

#[derive(Deserialize, ToSchema)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Serialize, ToSchema)]
pub struct TokenResponse {
    pub access_token: String,
    pub token_type: &'static str,
    /// Seconds until the access token expires.
    pub expires_in: i64,
    pub refresh_token: String,
    pub user: Me,
}

#[derive(Serialize, ToSchema)]
pub struct Me {
    pub user_id: Option<Uuid>,
    pub email: Option<String>,
    pub name: Option<String>,
    pub org_id: Uuid,
    pub org_name: Option<String>,
    pub org_kind: OrgKind,
    pub role: Role,
    pub via_api_key: bool,
}

#[derive(Deserialize, ToSchema)]
pub struct RefreshRequest {
    pub refresh_token: String,
}

async fn tokens_for(s: &AppState, user: &store::auth::UserRow) -> ApiResult<TokenResponse> {
    let (access_token, expires_in) = auth::issue_access(s, user.id, user.org_id, user.org_kind, user.role)?;
    let refresh_token = auth::random_token(32);
    s.store.insert_refresh(user.id, &auth::sha256(&refresh_token), Utc::now() + s.auth.refresh_ttl).await?;
    Ok(TokenResponse {
        access_token,
        token_type: "Bearer",
        expires_in,
        refresh_token,
        user: Me {
            user_id: Some(user.id),
            email: Some(user.email.clone()),
            name: user.name.clone(),
            org_id: user.org_id,
            org_name: Some(user.org_name.clone()),
            org_kind: user.org_kind,
            role: user.role,
            via_api_key: false,
        },
    })
}

/// Exchange email + password for tokens.
#[utoipa::path(post, operation_id = "login", path = "/v1/auth/login", tag = "auth", request_body = LoginRequest,
    responses((status = 200, body = TokenResponse), (status = 401, body = crate::error::ErrorBody)))]
pub async fn login(State(s): State<AppState>, Json(req): Json<LoginRequest>) -> ApiResult<Json<TokenResponse>> {
    let user = s.store.user_by_email(req.email.trim()).await?;
    // Verify against a dummy hash when the user doesn't exist, to keep timing flat.
    let hash = match &user {
        Some(u) => u.password_hash.clone(),
        None => auth::dummy_hash().await,
    };
    let ok = auth::verify_password(req.password, hash).await;
    let user = match user {
        Some(u) if ok && u.active => u,
        _ => {
            s.store.audit(None, None, None, "auth.login_failed", Some(req.email.trim()), serde_json::json!({})).await;
            return Err(ApiError::Unauthorized);
        }
    };
    s.store.touch_login(user.id).await?;
    s.store.audit(Some(user.org_id), Some(user.id), None, "auth.login", None, serde_json::json!({})).await;
    Ok(Json(tokens_for(&s, &user).await?))
}

/// Rotate a refresh token into a new token pair.
#[utoipa::path(post, operation_id = "refresh_token", path = "/v1/auth/refresh", tag = "auth", request_body = RefreshRequest,
    responses((status = 200, body = TokenResponse), (status = 401, body = crate::error::ErrorBody)))]
pub async fn refresh(State(s): State<AppState>, Json(req): Json<RefreshRequest>) -> ApiResult<Json<TokenResponse>> {
    let uid = s.store.take_refresh(&auth::sha256(&req.refresh_token)).await?.ok_or(ApiError::Unauthorized)?;
    let user = s.store.user(uid).await?.filter(|u| u.active).ok_or(ApiError::Unauthorized)?;
    Ok(Json(tokens_for(&s, &user).await?))
}

/// Revoke all refresh tokens of the current user.
#[utoipa::path(post, operation_id = "logout", path = "/v1/auth/logout", tag = "auth", security(("bearer" = [])), responses((status = 204)))]
pub async fn logout(State(s): State<AppState>, p: Principal) -> ApiResult<StatusCode> {
    s.store.revoke_user_tokens(p.user()?).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The authenticated principal.
#[utoipa::path(get, operation_id = "get_me", path = "/v1/auth/me", tag = "auth", security(("bearer" = [])), responses((status = 200, body = Me)))]
pub async fn me(State(s): State<AppState>, p: Principal) -> ApiResult<Json<Me>> {
    let user = match p.user_id {
        Some(id) => s.store.user(id).await?,
        None => None,
    };
    Ok(Json(Me {
        user_id: p.user_id,
        email: user.as_ref().map(|u| u.email.clone()),
        name: user.as_ref().and_then(|u| u.name.clone()),
        org_id: p.org_id,
        org_name: user.as_ref().map(|u| u.org_name.clone()),
        org_kind: p.org_kind,
        role: p.role,
        via_api_key: p.api_key_id.is_some(),
    }))
}
