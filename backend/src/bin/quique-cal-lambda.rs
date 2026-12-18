use axum::Router;
use lambda_http::{service_fn, Body, Error, Request, Response};
use quique_cal::config::Config;
use quique_cal::{build_state, email, ensure_admin, routes, run_migrations};
use sqlx::postgres::PgPoolOptions;
use tokio::sync::OnceCell;
use tower::ServiceExt;
use tracing_subscriber::EnvFilter;

static APP: OnceCell<Router> = OnceCell::const_new();

async fn init() -> Result<Router, String> {
    let config = Config::from_env()?;
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .connect(&config.database_url)
        .await
        .map_err(|e| format!("No se pudo conectar a PostgreSQL: {e}"))?;
    run_migrations(&pool)
        .await
        .map_err(|e| format!("Error aplicando migraciones: {e}"))?;
    ensure_admin(&pool, &config).await?;
    let state = build_state(pool, config)?;
    email::spawn_worker(state.clone());
    Ok(routes::build_router(state))
}

async fn handler(request: Request) -> Result<Response<Body>, Error> {
    let app = APP.get_or_try_init(init).await?;
    let (parts, body) = request.into_parts();
    let request = axum::http::Request::from_parts(
        parts,
        axum::body::Body::from(body.as_ref().to_vec()),
    );
    let response = app.clone().oneshot(request).await?;
    let (parts, body) = response.into_parts();
    let bytes = axum::body::to_bytes(body, usize::MAX).await?;
    Ok(Response::from_parts(parts, Body::from(bytes.to_vec())))
}

#[tokio::main]
async fn main() -> Result<(), Error> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn,tower_http=warn")),
        )
        .init();
    lambda_http::run(service_fn(handler)).await
}
