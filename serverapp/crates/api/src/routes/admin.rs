use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Utc};
use domain::{OrgKind, Role};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auth::{self, Principal},
    error::{ApiError, ApiResult},
    AppState,
};

#[derive(Serialize, ToSchema)]
pub struct UserDto {
    pub id: Uuid,
    pub org_id: Uuid,
    pub email: String,
    pub name: Option<String>,
    pub role: Role,
    pub active: bool,
    pub created_at: DateTime<Utc>,
    pub last_login_at: Option<DateTime<Utc>>,
}

impl From<store::auth::UserRow> for UserDto {
    fn from(u: store::auth::UserRow) -> Self {
        UserDto {
            id: u.id,
            org_id: u.org_id,
            email: u.email,
            name: u.name,
            role: u.role,
            active: u.active,
            created_at: u.created_at,
            last_login_at: u.last_login_at,
        }
    }
}

#[derive(Deserialize, ToSchema)]
pub struct CreateUser {
    pub email: String,
    pub name: Option<String>,
    pub password: String,
    pub role: Role,
    /// Superadmin only: create in another org.
    pub org_id: Option<Uuid>,
}

#[derive(Deserialize, ToSchema)]
pub struct UpdateUser {
    pub name: Option<String>,
    pub role: Option<Role>,
    pub active: Option<bool>,
    pub password: Option<String>,
}

fn check_role_grant(p: &Principal, role: Role) -> ApiResult<()> {
    if role == Role::Superadmin && !p.is_superadmin() {
        return Err(ApiError::Forbidden("only superadmins can grant superadmin"));
    }
    Ok(())
}

/// Users in your organisation (all users for superadmins).
#[utoipa::path(get, operation_id = "list_users", path = "/v1/users", tag = "admin", security(("bearer" = [])), responses((status = 200, body = Vec<UserDto>)))]
pub async fn list_users(State(s): State<AppState>, p: Principal) -> ApiResult<Json<Vec<UserDto>>> {
    p.require(Role::Admin)?;
    Ok(Json(s.store.users(p.org_scope()).await?.into_iter().map(Into::into).collect()))
}

#[utoipa::path(post, operation_id = "create_user", path = "/v1/users", tag = "admin", security(("bearer" = [])), request_body = CreateUser, responses((status = 201, body = UserDto)))]
pub async fn create_user(State(s): State<AppState>, p: Principal, Json(req): Json<CreateUser>) -> ApiResult<(StatusCode, Json<UserDto>)> {
    p.require(Role::Admin)?;
    check_role_grant(&p, req.role)?;
    auth::validate_password(&req.password)?;
    if !req.email.contains('@') {
        return Err(ApiError::BadRequest("invalid email".into()));
    }
    let org = match req.org_id {
        Some(o) if p.is_superadmin() => o,
        Some(o) if o != p.org_id => return Err(ApiError::Forbidden("cannot create users in another organisation")),
        _ => p.org_id,
    };
    let hash = auth::hash_password(req.password).await?;
    let u = s.store.create_user(org, req.email.trim(), req.name.as_deref(), &hash, req.role).await?;
    s.store.audit(Some(p.org_id), p.user_id, p.api_key_id, "user.create", Some(&u.id.to_string()), json!({"email": u.email, "role": u.role})).await;
    Ok((StatusCode::CREATED, Json(u.into())))
}

async fn load_scoped_user(s: &AppState, p: &Principal, id: Uuid) -> ApiResult<store::auth::UserRow> {
    let u = s.store.user(id).await?.ok_or(ApiError::NotFound)?;
    if !p.is_superadmin() && u.org_id != p.org_id {
        return Err(ApiError::NotFound);
    }
    Ok(u)
}

#[utoipa::path(patch, operation_id = "update_user", path = "/v1/users/{id}", tag = "admin", security(("bearer" = [])), params(("id" = Uuid, Path)),
    request_body = UpdateUser, responses((status = 200, body = UserDto)))]
pub async fn update_user(State(s): State<AppState>, p: Principal, Path(id): Path<Uuid>, Json(req): Json<UpdateUser>) -> ApiResult<Json<UserDto>> {
    let is_self = p.user_id == Some(id);
    // Anyone may change their own name/password; everything else needs admin.
    if !is_self || req.role.is_some() || req.active.is_some() {
        p.require(Role::Admin)?;
    }
    let target = load_scoped_user(&s, &p, id).await?;
    if let Some(r) = req.role {
        check_role_grant(&p, r)?;
    }
    if target.role == Role::Superadmin && !p.is_superadmin() {
        return Err(ApiError::Forbidden("cannot modify a superadmin"));
    }
    let hash = match req.password {
        Some(pw) => {
            auth::validate_password(&pw)?;
            Some(auth::hash_password(pw).await?)
        }
        None => None,
    };
    let u = s.store.update_user(id, req.name.as_deref(), req.role, req.active, hash.as_deref()).await?.ok_or(ApiError::NotFound)?;
    s.store
        .audit(
            Some(p.org_id),
            p.user_id,
            p.api_key_id,
            "user.update",
            Some(&id.to_string()),
            json!({"role": req.role, "active": req.active, "password_changed": hash.is_some()}),
        )
        .await;
    Ok(Json(u.into()))
}

#[utoipa::path(delete, operation_id = "delete_user", path = "/v1/users/{id}", tag = "admin", security(("bearer" = [])), params(("id" = Uuid, Path)), responses((status = 204)))]
pub async fn delete_user(State(s): State<AppState>, p: Principal, Path(id): Path<Uuid>) -> ApiResult<StatusCode> {
    p.require(Role::Admin)?;
    if p.user_id == Some(id) {
        return Err(ApiError::BadRequest("you cannot delete yourself".into()));
    }
    let target = load_scoped_user(&s, &p, id).await?;
    if target.role == Role::Superadmin && !p.is_superadmin() {
        return Err(ApiError::Forbidden("cannot delete a superadmin"));
    }
    s.store.delete_user(id).await?;
    s.store.audit(Some(p.org_id), p.user_id, p.api_key_id, "user.delete", Some(&id.to_string()), json!({})).await;
    Ok(StatusCode::NO_CONTENT)
}

// ───────────── API keys ─────────────

#[derive(Serialize, ToSchema)]
pub struct ApiKeyDto {
    pub id: Uuid,
    pub name: String,
    /// First characters of the key, to recognise it.
    pub prefix: String,
    pub role: Role,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
}

impl From<store::auth::ApiKeyRow> for ApiKeyDto {
    fn from(k: store::auth::ApiKeyRow) -> Self {
        ApiKeyDto { id: k.id, name: k.name, prefix: k.prefix, role: k.role, created_at: k.created_at, last_used_at: k.last_used_at, revoked_at: k.revoked_at }
    }
}

#[derive(Deserialize, ToSchema)]
pub struct CreateApiKey {
    pub name: String,
    #[serde(default = "default_key_role")]
    pub role: Role,
}

fn default_key_role() -> Role {
    Role::Analyst
}

#[derive(Serialize, ToSchema)]
pub struct CreatedApiKey {
    #[serde(flatten)]
    pub info: ApiKeyDto,
    /// The full key. Shown once; store it securely.
    pub key: String,
}

#[utoipa::path(get, operation_id = "list_api_keys", path = "/v1/api-keys", tag = "admin", security(("bearer" = [])), responses((status = 200, body = Vec<ApiKeyDto>)))]
pub async fn list_keys(State(s): State<AppState>, p: Principal) -> ApiResult<Json<Vec<ApiKeyDto>>> {
    p.require(Role::Admin)?;
    Ok(Json(s.store.api_keys(p.org_id).await?.into_iter().map(Into::into).collect()))
}

#[utoipa::path(post, operation_id = "create_api_key", path = "/v1/api-keys", tag = "admin", security(("bearer" = [])), request_body = CreateApiKey, responses((status = 201, body = CreatedApiKey)))]
pub async fn create_key(State(s): State<AppState>, p: Principal, Json(req): Json<CreateApiKey>) -> ApiResult<(StatusCode, Json<CreatedApiKey>)> {
    p.require(Role::Admin)?;
    p.user()?;
    if req.role > Role::Admin {
        return Err(ApiError::BadRequest("API keys can be at most admin".into()));
    }
    let key = auth::new_api_key();
    let row = s.store.create_api_key(p.org_id, req.name.trim(), &key[..12], &auth::sha256(&key), req.role, p.user_id).await?;
    s.store.audit(Some(p.org_id), p.user_id, None, "api_key.create", Some(&row.id.to_string()), json!({"name": row.name})).await;
    Ok((StatusCode::CREATED, Json(CreatedApiKey { info: row.into(), key })))
}

#[utoipa::path(delete, operation_id = "revoke_api_key", path = "/v1/api-keys/{id}", tag = "admin", security(("bearer" = [])), params(("id" = Uuid, Path)), responses((status = 204)))]
pub async fn revoke_key(State(s): State<AppState>, p: Principal, Path(id): Path<Uuid>) -> ApiResult<StatusCode> {
    p.require(Role::Admin)?;
    if !s.store.revoke_api_key(p.org_id, id).await? {
        return Err(ApiError::NotFound);
    }
    s.store.audit(Some(p.org_id), p.user_id, p.api_key_id, "api_key.revoke", Some(&id.to_string()), json!({})).await;
    Ok(StatusCode::NO_CONTENT)
}

// ───────────── organisations (superadmin) ─────────────

#[derive(Serialize, ToSchema)]
pub struct OrgDto {
    pub id: Uuid,
    pub name: String,
    pub kind: OrgKind,
    pub created_at: DateTime<Utc>,
}

#[derive(Deserialize, ToSchema)]
pub struct CreateOrg {
    pub name: String,
    pub kind: OrgKind,
}

#[utoipa::path(get, operation_id = "list_orgs", path = "/v1/orgs", tag = "admin", security(("bearer" = [])), responses((status = 200, body = Vec<OrgDto>)))]
pub async fn list_orgs(State(s): State<AppState>, p: Principal) -> ApiResult<Json<Vec<OrgDto>>> {
    p.require(Role::Superadmin)?;
    Ok(Json(s.store.orgs().await?.into_iter().map(|o| OrgDto { id: o.id, name: o.name, kind: o.kind, created_at: o.created_at }).collect()))
}

#[utoipa::path(post, operation_id = "create_org", path = "/v1/orgs", tag = "admin", security(("bearer" = [])), request_body = CreateOrg, responses((status = 201, body = OrgDto)))]
pub async fn create_org(State(s): State<AppState>, p: Principal, Json(req): Json<CreateOrg>) -> ApiResult<(StatusCode, Json<OrgDto>)> {
    p.require(Role::Superadmin)?;
    let o = s.store.create_org(req.name.trim(), req.kind).await?;
    s.store.audit(Some(p.org_id), p.user_id, None, "org.create", Some(&o.id.to_string()), json!({"name": o.name})).await;
    Ok((StatusCode::CREATED, Json(OrgDto { id: o.id, name: o.name, kind: o.kind, created_at: o.created_at })))
}
