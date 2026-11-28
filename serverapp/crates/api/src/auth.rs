//! Authentication: argon2 passwords, short-lived JWT access tokens, rotating
//! refresh tokens, and organisation API keys (`cgk_…`).

use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Algorithm, Argon2, Params, Version,
};
use axum::{extract::FromRequestParts, http::request::Parts};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::Utc;
use domain::{OrgKind, Role};
use jsonwebtoken::{Header, Validation};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{
    error::{ApiError, ApiResult},
    AppState,
};

pub const API_KEY_PREFIX: &str = "cgk_";

/// Who is calling.
#[derive(Debug, Clone)]
pub struct Principal {
    pub user_id: Option<Uuid>,
    pub api_key_id: Option<Uuid>,
    pub org_id: Uuid,
    pub org_kind: OrgKind,
    pub role: Role,
}

impl Principal {
    pub fn require(&self, min: Role) -> ApiResult<()> {
        if self.role >= min {
            Ok(())
        } else {
            Err(ApiError::Forbidden("insufficient role"))
        }
    }

    /// Tripwires and cases are for public-sector orgs (and operators).
    pub fn require_public(&self) -> ApiResult<()> {
        if self.org_kind == OrgKind::Public || self.role == Role::Superadmin {
            Ok(())
        } else {
            Err(ApiError::Forbidden("available to public-sector organisations only"))
        }
    }

    pub fn is_superadmin(&self) -> bool {
        self.role == Role::Superadmin
    }

    /// Org filter for queries: `None` = all orgs (superadmin).
    pub fn org_scope(&self) -> Option<Uuid> {
        (!self.is_superadmin()).then_some(self.org_id)
    }

    pub fn user(&self) -> ApiResult<Uuid> {
        self.user_id.ok_or(ApiError::Forbidden("this action needs a user, not an API key"))
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Claims {
    pub sub: Uuid,
    pub org: Uuid,
    pub kind: OrgKind,
    pub role: Role,
    pub iat: i64,
    pub exp: i64,
}

fn argon() -> Argon2<'static> {
    // OWASP minimum (19 MiB, t=2, p=1): ~40 ms on one shared core.
    Argon2::new(Algorithm::Argon2id, Version::V0x13, Params::new(19 * 1024, 2, 1, None).expect("valid argon2 params"))
}

pub async fn hash_password(pw: String) -> ApiResult<String> {
    tokio::task::spawn_blocking(move || {
        let salt = SaltString::generate(&mut OsRng);
        argon().hash_password(pw.as_bytes(), &salt).map(|h| h.to_string())
    })
    .await
    .map_err(|e| ApiError::Internal(e.to_string()))?
    .map_err(|e| ApiError::Internal(e.to_string()))
}

pub async fn verify_password(pw: String, hash: String) -> bool {
    tokio::task::spawn_blocking(move || PasswordHash::new(&hash).map(|h| argon().verify_password(pw.as_bytes(), &h).is_ok()).unwrap_or(false))
        .await
        .unwrap_or(false)
}

/// A real hash to verify against for unknown emails (flat login timing).
pub async fn dummy_hash() -> String {
    static DUMMY: tokio::sync::OnceCell<String> = tokio::sync::OnceCell::const_new();
    DUMMY.get_or_init(|| async { hash_password(random_token(16)).await.unwrap_or_default() }).await.clone()
}

pub fn validate_password(pw: &str) -> ApiResult<()> {
    if pw.chars().count() < 10 {
        return Err(ApiError::BadRequest("password must be at least 10 characters".into()));
    }
    Ok(())
}

pub fn sha256(s: &str) -> Vec<u8> {
    Sha256::digest(s.as_bytes()).to_vec()
}

pub fn random_token(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    rand::thread_rng().fill_bytes(&mut b);
    URL_SAFE_NO_PAD.encode(b)
}

pub fn new_api_key() -> String {
    format!("{API_KEY_PREFIX}{}", random_token(32))
}

pub fn issue_access(state: &AppState, user: Uuid, org: Uuid, kind: OrgKind, role: Role) -> ApiResult<(String, i64)> {
    let now = Utc::now();
    let exp = now + state.auth.access_ttl;
    let claims = Claims { sub: user, org, kind, role, iat: now.timestamp(), exp: exp.timestamp() };
    let token = jsonwebtoken::encode(&Header::default(), &claims, &state.auth.encoding).map_err(|e| ApiError::Internal(e.to_string()))?;
    Ok((token, state.auth.access_ttl.num_seconds()))
}

/// Resolve a bearer credential (JWT or API key) into a principal.
pub async fn authenticate(state: &AppState, credential: &str) -> ApiResult<Principal> {
    if credential.starts_with(API_KEY_PREFIX) {
        let key = state.store.api_key_by_hash(&sha256(credential)).await?.ok_or(ApiError::Unauthorized)?;
        return Ok(Principal { user_id: None, api_key_id: Some(key.id), org_id: key.org_id, org_kind: key.org_kind, role: key.role.min(Role::Admin) });
    }
    let data = jsonwebtoken::decode::<Claims>(credential, &state.auth.decoding, &Validation::default()).map_err(|_| ApiError::Unauthorized)?;
    let c = data.claims;
    Ok(Principal { user_id: Some(c.sub), api_key_id: None, org_id: c.org, org_kind: c.kind, role: c.role })
}

impl FromRequestParts<AppState> for Principal {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let h = &parts.headers;
        let cred = h
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer ").or_else(|| v.strip_prefix("bearer ")))
            .or_else(|| h.get("x-api-key").and_then(|v| v.to_str().ok()))
            .map(str::trim)
            .ok_or(ApiError::Unauthorized)?
            .to_string();
        authenticate(state, &cred).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn password_roundtrip() {
        let h = hash_password("correct horse battery".into()).await.unwrap();
        assert!(verify_password("correct horse battery".into(), h.clone()).await);
        assert!(!verify_password("wrong".into(), h).await);
    }

    #[test]
    fn api_keys_are_prefixed_and_unique() {
        let (a, b) = (new_api_key(), new_api_key());
        assert!(a.starts_with(API_KEY_PREFIX) && a.len() > 40 && a != b);
    }
}
