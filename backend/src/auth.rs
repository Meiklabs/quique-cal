use argon2::Argon2;
use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use axum::extract::{Request, State};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::Response;
use sha2::{Digest, Sha256};
use sqlx::FromRow;
use uuid::Uuid;

use crate::error::AppError;
use crate::state::AppState;

pub const SESSION_COOKIE: &str = "qc_session";

#[derive(Debug, Clone, FromRow)]
pub struct UserRow {
    pub id: Uuid,
    pub email: String,
    pub name: String,
    pub timezone: String,
    pub password_hash: String,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone)]
pub struct CurrentUser {
    pub id: Uuid,
    pub email: String,
    pub name: String,
    pub timezone: String,
}

pub fn hash_password(password: &str) -> Result<String, AppError> {
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|h| h.to_string())
        .map_err(AppError::internal)
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash)
        .ok()
        .and_then(|parsed| {
            Argon2::default()
                .verify_password(password.as_bytes(), &parsed)
                .ok()
        })
        .is_some()
}

pub fn generate_token() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

pub fn hash_token(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    hex::encode(digest)
}

pub fn cookie_value(headers: &axum::http::HeaderMap, name: &str) -> Option<String> {
    headers
        .get(axum::http::header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .filter_map(|part| part.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

pub fn session_cookie(token: &str, max_age_secs: i64, secure: bool) -> String {
    // En HTTPS el frontend puede vivir en otro sitio (Amplify vs. contenedor): None permite enviarla con credentials.
    let same_site = if secure { "None" } else { "Lax" };
    let mut cookie = format!(
        "{SESSION_COOKIE}={token}; HttpOnly; Path=/; SameSite={same_site}; Max-Age={max_age_secs}"
    );
    if secure {
        cookie.push_str("; Secure");
    }
    cookie
}

pub fn clear_cookie(secure: bool) -> String {
    let same_site = if secure { "None" } else { "Lax" };
    let mut cookie = format!("{SESSION_COOKIE}=; HttpOnly; Path=/; SameSite={same_site}; Max-Age=0");
    if secure {
        cookie.push_str("; Secure");
    }
    cookie
}

pub async fn require_admin(
    State(state): State<AppState>,
    mut req: Request,
    next: Next,
) -> Result<Response, AppError> {
    let token = cookie_value(req.headers(), SESSION_COOKIE).ok_or(AppError::Unauthorized)?;
    let token_hash = hash_token(&token);
    let row: Option<(Uuid, String, String, String)> = sqlx::query_as(
        "SELECT u.id, u.email, u.name, u.timezone
         FROM sessions s JOIN users u ON u.id = s.user_id
         WHERE s.token_hash = $1 AND s.expires_at > now()",
    )
    .bind(&token_hash)
    .fetch_optional(&state.pool)
    .await?;
    let (id, email, name, timezone) = row.ok_or(AppError::Unauthorized)?;

    if !matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS)
        && req.headers().get("x-csrf").and_then(|v| v.to_str().ok()) != Some("1")
    {
        return Err(AppError::Forbidden);
    }

    req.extensions_mut().insert(CurrentUser {
        id,
        email,
        name,
        timezone,
    });
    Ok(next.run(req).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secure_cookie_allows_cross_site_requests() {
        let cookie = session_cookie("tok", 60, true);
        assert!(cookie.contains("SameSite=None"));
        assert!(cookie.contains("; Secure"));
        let cleared = clear_cookie(true);
        assert!(cleared.contains("SameSite=None"));
        assert!(cleared.contains("; Secure"));
        assert!(session_cookie("tok", 60, false).contains("SameSite=Lax"));
    }
}
