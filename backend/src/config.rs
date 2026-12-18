use std::env;

#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    pub port: u16,
    pub app_url: String,
    pub cookie_secure: bool,
    pub admin_email: Option<String>,
    pub admin_name: String,
    pub admin_password: Option<String>,
    pub admin_timezone: String,
    pub smtp_url: Option<String>,
    pub mail_from: String,
    pub session_ttl_days: i64,
}

fn non_empty(key: &str) -> Option<String> {
    env::var(key)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn bool_env(key: &str, default: bool) -> bool {
    match non_empty(key).as_deref() {
        Some("false" | "0" | "no") => false,
        Some("true" | "1" | "yes") => true,
        _ => default,
    }
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let database_url =
            non_empty("DATABASE_URL").ok_or_else(|| "DATABASE_URL es obligatorio".to_string())?;
        let port = non_empty("PORT")
            .map(|p| {
                p.parse::<u16>()
                    .map_err(|_| "PORT no es un número válido".to_string())
            })
            .transpose()?
            .unwrap_or(8080);
        let session_ttl_days = non_empty("SESSION_TTL_DAYS")
            .map(|v| {
                v.parse::<i64>()
                    .map_err(|_| "SESSION_TTL_DAYS inválido".to_string())
            })
            .transpose()?
            .filter(|v| (1..=365).contains(v))
            .unwrap_or(14);
        Ok(Self {
            database_url,
            port,
            app_url: non_empty("APP_URL").unwrap_or_else(|| "http://localhost:5173".into()),
            cookie_secure: bool_env("COOKIE_SECURE", true),
            admin_email: non_empty("ADMIN_EMAIL"),
            admin_name: non_empty("ADMIN_NAME").unwrap_or_else(|| "Administrador".into()),
            admin_password: non_empty("ADMIN_PASSWORD"),
            admin_timezone: non_empty("ADMIN_TIMEZONE").unwrap_or_else(|| "UTC".into()),
            smtp_url: non_empty("SMTP_URL"),
            mail_from: non_empty("MAIL_FROM")
                .unwrap_or_else(|| "Quique Cal <no-reply@localhost>".into()),
            session_ttl_days,
        })
    }
}
