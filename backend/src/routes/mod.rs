pub mod admin;
pub mod public;

use axum::extract::State;
use axum::http::{HeaderName, HeaderValue, Method, header};
use axum::routing::{get, post, put};
use axum::{Json, Router, middleware};
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::trace::TraceLayer;

use crate::auth;
use crate::error::AppError;
use crate::state::AppState;

async fn health(State(state): State<AppState>) -> Result<Json<serde_json::Value>, AppError> {
    let _: i32 = sqlx::query_scalar("SELECT 1")
        .fetch_one(&state.pool)
        .await?;
    Ok(Json(serde_json::json!({ "status": "ok" })))
}

pub fn build_router(state: AppState) -> Router {
    let origins: Vec<HeaderValue> = state
        .config
        .app_url
        .split(',')
        .map(str::trim)
        .filter(|origin| !origin.is_empty())
        .filter_map(|origin| HeaderValue::from_str(origin).ok())
        .collect();
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list(origins))
        .allow_credentials(true)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([header::CONTENT_TYPE, HeaderName::from_static("x-csrf")]);

    let admin_routes = Router::new()
        .route("/me", get(admin::me).patch(admin::update_me))
        .route("/schedule", get(admin::get_schedule))
        .route("/schedule/weekly", put(admin::put_weekly))
        .route(
            "/schedule/overrides/{date}",
            put(admin::put_override).delete(admin::delete_override),
        )
        .route(
            "/event-types",
            get(admin::list_event_types).post(admin::create_event_type),
        )
        .route(
            "/event-types/{id}",
            get(admin::get_event_type)
                .patch(admin::update_event_type)
                .delete(admin::delete_event_type),
        )
        .route("/bookings", get(admin::list_bookings))
        .route("/bookings/{id}/cancel", post(admin::admin_cancel_booking))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            auth::require_admin,
        ));

    let api = Router::new()
        .route("/admin/login", post(admin::login))
        .route("/admin/logout", post(admin::logout))
        .nest("/admin", admin_routes)
        .nest("/public", public::router());

    Router::new()
        .route("/health", get(health))
        .nest("/api", api)
        .layer(TraceLayer::new_for_http())
        .layer(cors)
        .with_state(state)
}
