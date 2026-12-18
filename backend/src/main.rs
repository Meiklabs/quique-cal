use quique_cal::config::Config;
use quique_cal::email;
use quique_cal::{build_state, ensure_admin, routes, run_migrations};
use sqlx::postgres::PgPoolOptions;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn,tower_http=warn")),
        )
        .init();

    let config = match Config::from_env() {
        Ok(config) => config,
        Err(err) => {
            eprintln!("Configuración inválida: {err}");
            std::process::exit(1);
        }
    };
    let pool = match PgPoolOptions::new()
        .max_connections(10)
        .connect(&config.database_url)
        .await
    {
        Ok(pool) => pool,
        Err(err) => {
            eprintln!("No se pudo conectar a PostgreSQL: {err}");
            std::process::exit(1);
        }
    };
    if let Err(err) = run_migrations(&pool).await {
        eprintln!("Error aplicando migraciones: {err}");
        std::process::exit(1);
    }
    if let Err(err) = ensure_admin(&pool, &config).await {
        eprintln!("{err}");
        std::process::exit(1);
    }
    let state = match build_state(pool, config) {
        Ok(state) => state,
        Err(err) => {
            eprintln!("{err}");
            std::process::exit(1);
        }
    };
    email::spawn_worker(state.clone());
    let port = state.config.port;
    let app = routes::build_router(state);
    let listener = match tokio::net::TcpListener::bind(("0.0.0.0", port)).await {
        Ok(listener) => listener,
        Err(err) => {
            eprintln!("No se pudo abrir el puerto {port}: {err}");
            std::process::exit(1);
        }
    };
    tracing::info!("API escuchando en el puerto {port}");
    if let Err(err) = axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
    {
        eprintln!("Error del servidor: {err}");
    }
}
