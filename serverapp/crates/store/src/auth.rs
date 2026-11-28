use chrono::{DateTime, Utc};
use domain::{OrgKind, Role};
use uuid::Uuid;

use crate::{parse_or, Result, Store};

#[derive(Debug, Clone, serde::Serialize)]
pub struct OrgRow {
    pub id: Uuid,
    pub name: String,
    pub kind: OrgKind,
    pub created_at: DateTime<Utc>,
}

/// A user joined with their org.
#[derive(Debug, Clone)]
pub struct UserRow {
    pub id: Uuid,
    pub org_id: Uuid,
    pub org_name: String,
    pub org_kind: OrgKind,
    pub email: String,
    pub name: Option<String>,
    pub password_hash: String,
    pub role: Role,
    pub active: bool,
    pub created_at: DateTime<Utc>,
    pub last_login_at: Option<DateTime<Utc>>,
}

#[derive(sqlx::FromRow)]
struct RawUser {
    id: Uuid,
    org_id: Uuid,
    org_name: String,
    org_kind: String,
    email: String,
    name: Option<String>,
    password_hash: String,
    role: String,
    active: bool,
    created_at: DateTime<Utc>,
    last_login_at: Option<DateTime<Utc>>,
}

impl From<RawUser> for UserRow {
    fn from(r: RawUser) -> Self {
        UserRow {
            id: r.id,
            org_id: r.org_id,
            org_name: r.org_name,
            org_kind: parse_or(&r.org_kind, OrgKind::Commercial),
            email: r.email,
            name: r.name,
            password_hash: r.password_hash,
            role: parse_or(&r.role, Role::Viewer),
            active: r.active,
            created_at: r.created_at,
            last_login_at: r.last_login_at,
        }
    }
}

const USER_SELECT: &str = "SELECT u.id, u.org_id, o.name AS org_name, o.kind AS org_kind, u.email, u.name, u.password_hash, u.role, u.active,
            u.created_at, u.last_login_at
     FROM users u JOIN orgs o ON o.id = u.org_id";

#[derive(Debug, Clone)]
pub struct ApiKeyRow {
    pub id: Uuid,
    pub org_id: Uuid,
    pub org_kind: OrgKind,
    pub name: String,
    pub prefix: String,
    pub role: Role,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
}

#[derive(sqlx::FromRow)]
struct RawKey {
    id: Uuid,
    org_id: Uuid,
    org_kind: String,
    name: String,
    prefix: String,
    role: String,
    created_at: DateTime<Utc>,
    last_used_at: Option<DateTime<Utc>>,
    revoked_at: Option<DateTime<Utc>>,
}

impl From<RawKey> for ApiKeyRow {
    fn from(r: RawKey) -> Self {
        ApiKeyRow {
            id: r.id,
            org_id: r.org_id,
            org_kind: parse_or(&r.org_kind, OrgKind::Commercial),
            name: r.name,
            prefix: r.prefix,
            role: parse_or(&r.role, Role::Viewer),
            created_at: r.created_at,
            last_used_at: r.last_used_at,
            revoked_at: r.revoked_at,
        }
    }
}

const KEY_SELECT: &str = "SELECT k.id, k.org_id, o.kind AS org_kind, k.name, k.prefix, k.role, k.created_at, k.last_used_at, k.revoked_at
     FROM api_keys k JOIN orgs o ON o.id = k.org_id";

impl Store {
    pub async fn create_org(&self, name: &str, kind: OrgKind) -> Result<OrgRow> {
        let id = Uuid::new_v4();
        let (created_at,): (DateTime<Utc>,) = sqlx::query_as("INSERT INTO orgs (id, name, kind) VALUES ($1, $2, $3) RETURNING created_at")
            .bind(id)
            .bind(name)
            .bind(kind.as_str())
            .fetch_one(&self.pool)
            .await?;
        Ok(OrgRow { id, name: name.into(), kind, created_at })
    }

    pub async fn org_by_name(&self, name: &str) -> Result<Option<OrgRow>> {
        let r: Option<(Uuid, String, String, DateTime<Utc>)> =
            sqlx::query_as("SELECT id, name, kind, created_at FROM orgs WHERE name = $1").bind(name).fetch_optional(&self.pool).await?;
        Ok(r.map(|(id, name, kind, created_at)| OrgRow { id, name, kind: parse_or(&kind, OrgKind::Commercial), created_at }))
    }

    pub async fn orgs(&self) -> Result<Vec<OrgRow>> {
        let rows: Vec<(Uuid, String, String, DateTime<Utc>)> =
            sqlx::query_as("SELECT id, name, kind, created_at FROM orgs ORDER BY name").fetch_all(&self.pool).await?;
        Ok(rows.into_iter().map(|(id, name, kind, created_at)| OrgRow { id, name, kind: parse_or(&kind, OrgKind::Commercial), created_at }).collect())
    }

    pub async fn create_user(&self, org: Uuid, email: &str, name: Option<&str>, password_hash: &str, role: Role) -> Result<UserRow> {
        let id = Uuid::new_v4();
        sqlx::query("INSERT INTO users (id, org_id, email, name, password_hash, role) VALUES ($1, $2, lower($3), $4, $5, $6)")
            .bind(id)
            .bind(org)
            .bind(email)
            .bind(name)
            .bind(password_hash)
            .bind(role.as_str())
            .execute(&self.pool)
            .await?;
        Ok(self.user(id).await?.expect("just inserted"))
    }

    pub async fn user(&self, id: Uuid) -> Result<Option<UserRow>> {
        let r: Option<RawUser> = sqlx::query_as(&format!("{USER_SELECT} WHERE u.id = $1")).bind(id).fetch_optional(&self.pool).await?;
        Ok(r.map(Into::into))
    }

    pub async fn user_by_email(&self, email: &str) -> Result<Option<UserRow>> {
        let r: Option<RawUser> = sqlx::query_as(&format!("{USER_SELECT} WHERE u.email = lower($1)")).bind(email).fetch_optional(&self.pool).await?;
        Ok(r.map(Into::into))
    }

    pub async fn users(&self, org: Option<Uuid>) -> Result<Vec<UserRow>> {
        let rows: Vec<RawUser> =
            sqlx::query_as(&format!("{USER_SELECT} WHERE ($1::uuid IS NULL OR u.org_id = $1) ORDER BY u.email")).bind(org).fetch_all(&self.pool).await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    pub async fn update_user(
        &self,
        id: Uuid,
        name: Option<&str>,
        role: Option<Role>,
        active: Option<bool>,
        password_hash: Option<&str>,
    ) -> Result<Option<UserRow>> {
        sqlx::query(
            "UPDATE users SET name = COALESCE($2, name), role = COALESCE($3, role), active = COALESCE($4, active),
                              password_hash = COALESCE($5, password_hash)
             WHERE id = $1",
        )
        .bind(id)
        .bind(name)
        .bind(role.map(|r| r.as_str()))
        .bind(active)
        .bind(password_hash)
        .execute(&self.pool)
        .await?;
        if active == Some(false) || password_hash.is_some() {
            self.revoke_user_tokens(id).await?;
        }
        self.user(id).await
    }

    pub async fn delete_user(&self, id: Uuid) -> Result<bool> {
        Ok(sqlx::query("DELETE FROM users WHERE id = $1").bind(id).execute(&self.pool).await?.rows_affected() == 1)
    }

    pub async fn touch_login(&self, id: Uuid) -> Result<()> {
        sqlx::query("UPDATE users SET last_login_at = now() WHERE id = $1").bind(id).execute(&self.pool).await?;
        Ok(())
    }

    // ───────────── refresh tokens ─────────────

    pub async fn insert_refresh(&self, user: Uuid, hash: &[u8], expires_at: DateTime<Utc>) -> Result<()> {
        sqlx::query("INSERT INTO refresh_tokens (id, user_id, token_hash, expires_at) VALUES ($1, $2, $3, $4)")
            .bind(Uuid::new_v4())
            .bind(user)
            .bind(hash)
            .bind(expires_at)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Consume a refresh token (rotation): returns its user if it was valid.
    pub async fn take_refresh(&self, hash: &[u8]) -> Result<Option<Uuid>> {
        let r: Option<(Uuid,)> = sqlx::query_as(
            "UPDATE refresh_tokens SET revoked_at = now()
             WHERE token_hash = $1 AND revoked_at IS NULL AND expires_at > now() RETURNING user_id",
        )
        .bind(hash)
        .fetch_optional(&self.pool)
        .await?;
        Ok(r.map(|x| x.0))
    }

    pub async fn revoke_user_tokens(&self, user: Uuid) -> Result<()> {
        sqlx::query("UPDATE refresh_tokens SET revoked_at = now() WHERE user_id = $1 AND revoked_at IS NULL").bind(user).execute(&self.pool).await?;
        Ok(())
    }

    // ───────────── API keys ─────────────

    pub async fn create_api_key(&self, org: Uuid, name: &str, prefix: &str, hash: &[u8], role: Role, by: Option<Uuid>) -> Result<ApiKeyRow> {
        let id = Uuid::new_v4();
        sqlx::query("INSERT INTO api_keys (id, org_id, name, prefix, key_hash, role, created_by) VALUES ($1, $2, $3, $4, $5, $6, $7)")
            .bind(id)
            .bind(org)
            .bind(name)
            .bind(prefix)
            .bind(hash)
            .bind(role.as_str())
            .bind(by)
            .execute(&self.pool)
            .await?;
        let r: RawKey = sqlx::query_as(&format!("{KEY_SELECT} WHERE k.id = $1")).bind(id).fetch_one(&self.pool).await?;
        Ok(r.into())
    }

    pub async fn api_keys(&self, org: Uuid) -> Result<Vec<ApiKeyRow>> {
        let rows: Vec<RawKey> = sqlx::query_as(&format!("{KEY_SELECT} WHERE k.org_id = $1 ORDER BY k.created_at DESC")).bind(org).fetch_all(&self.pool).await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    pub async fn api_key_by_hash(&self, hash: &[u8]) -> Result<Option<ApiKeyRow>> {
        let r: Option<RawKey> =
            sqlx::query_as(&format!("{KEY_SELECT} WHERE k.key_hash = $1 AND k.revoked_at IS NULL")).bind(hash).fetch_optional(&self.pool).await?;
        if let Some(k) = &r {
            sqlx::query("UPDATE api_keys SET last_used_at = now() WHERE id = $1 AND (last_used_at IS NULL OR last_used_at < now() - interval '1 minute')")
                .bind(k.id)
                .execute(&self.pool)
                .await?;
        }
        Ok(r.map(Into::into))
    }

    pub async fn revoke_api_key(&self, org: Uuid, id: Uuid) -> Result<bool> {
        Ok(sqlx::query("UPDATE api_keys SET revoked_at = now() WHERE id = $1 AND org_id = $2 AND revoked_at IS NULL")
            .bind(id)
            .bind(org)
            .execute(&self.pool)
            .await?
            .rows_affected()
            == 1)
    }
}
