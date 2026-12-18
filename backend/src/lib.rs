pub mod auth;
pub mod config;
pub mod domain;
pub mod email;
pub mod error;
pub mod routes;
pub mod state;

use std::sync::Arc;

use sqlx::PgPool;
use sqlx::migrate::Migrator;

use crate::config::Config;
use crate::domain::availability::parse_tz;
use crate::email::Mailer;
use crate::state::AppState;

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

pub async fn run_migrations(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    MIGRATOR.run(pool).await
}

pub fn build_state(pool: PgPool, config: Config) -> Result<AppState, String> {
    let mailer = Mailer::from_config(&config)?;
    Ok(AppState {
        pool,
        config: Arc::new(config),
        mailer,
    })
}

pub async fn ensure_admin(pool: &PgPool, config: &Config) -> Result<(), String> {
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(pool)
        .await
        .map_err(|e| e.to_string())?;
    if count > 0 {
        return Ok(());
    }
    let email = config.admin_email.clone().ok_or(
        "No hay usuarios: define ADMIN_EMAIL y ADMIN_PASSWORD para crear el administrador.",
    )?;
    let password = config
        .admin_password
        .clone()
        .ok_or("Falta ADMIN_PASSWORD para crear el administrador.")?;
    if password.len() < 8 {
        return Err("ADMIN_PASSWORD debe tener al menos 8 caracteres.".into());
    }
    let tz = parse_tz(&config.admin_timezone)
        .map_err(|_| format!("ADMIN_TIMEZONE inválida: {}", config.admin_timezone))?;
    let hash = auth::hash_password(&password)
        .map_err(|_| "No se pudo cifrar la contraseña.".to_string())?;
    sqlx::query("INSERT INTO users (email, name, timezone, password_hash) VALUES ($1, $2, $3, $4)")
        .bind(email.trim().to_lowercase())
        .bind(&config.admin_name)
        .bind(tz.name())
        .bind(&hash)
        .execute(pool)
        .await
        .map_err(|e| e.to_string())?;
    tracing::info!(admin = %email, "administrador inicial creado");
    Ok(())
}
