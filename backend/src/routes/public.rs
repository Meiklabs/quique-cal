use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::auth::UserRow;
use crate::domain::availability::{parse_date, parse_tz};
use crate::domain::bookings::{self, BookingView, CreateBookingInput, EventType};
use crate::domain::slots::{MAX_RANGE_DAYS, Slot};
use crate::error::AppError;
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/event-types/{slug}", get(get_event_type))
        .route("/event-types/{slug}/slots", get(get_slots))
        .route("/event-types/{slug}/bookings", post(create_booking))
        .route("/bookings/{token}", get(get_booking))
        .route("/bookings/{token}/cancel", post(cancel_booking))
        .route("/bookings/{token}/reschedule", post(reschedule_booking))
}

#[derive(Serialize)]
struct PublicEventType {
    slug: String,
    title: String,
    description: String,
    duration_minutes: i32,
    location: String,
    host_name: String,
    timezone: String,
}

async fn load_public_event(state: &AppState, slug: &str) -> Result<(EventType, UserRow), AppError> {
    let event: Option<EventType> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {} FROM event_types WHERE slug = $1 AND is_active = true",
        bookings::EVENT_TYPE_COLUMNS
    )))
    .bind(slug)
    .fetch_optional(&state.pool)
    .await?;
    let event = event.ok_or(AppError::NotFound)?;
    let host: UserRow = sqlx::query_as(
        "SELECT id, email, name, timezone, password_hash, created_at FROM users WHERE id = $1",
    )
    .bind(event.owner_id)
    .fetch_one(&state.pool)
    .await?;
    Ok((event, host))
}

async fn get_event_type(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> Result<Json<PublicEventType>, AppError> {
    let (event, host) = load_public_event(&state, &slug).await?;
    Ok(Json(PublicEventType {
        slug: event.slug,
        title: event.title,
        description: event.description,
        duration_minutes: event.duration_minutes,
        location: event.location,
        host_name: host.name,
        timezone: host.timezone,
    }))
}

#[derive(Deserialize)]
pub struct SlotsQuery {
    from: Option<String>,
    to: Option<String>,
}

#[derive(Serialize)]
struct SlotsResponse {
    timezone: String,
    slots: Vec<Slot>,
}

fn validate_range(from: NaiveDate, to: NaiveDate) -> Result<(), AppError> {
    if to < from {
        return Err(AppError::BadRequest(
            "'to' no puede ser anterior a 'from'.".into(),
        ));
    }
    if (to - from).num_days() > MAX_RANGE_DAYS {
        return Err(AppError::BadRequest(format!(
            "El rango máximo es de {} días.",
            MAX_RANGE_DAYS + 1
        )));
    }
    Ok(())
}

async fn get_slots(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    Query(query): Query<SlotsQuery>,
) -> Result<Json<SlotsResponse>, AppError> {
    let (event, host) = load_public_event(&state, &slug).await?;
    let host_tz = parse_tz(&host.timezone)?;
    let now = Utc::now();
    let today = now.with_timezone(&host_tz).date_naive();
    let from = query
        .from
        .as_deref()
        .map(parse_date)
        .transpose()?
        .unwrap_or(today);
    let to = query
        .to
        .as_deref()
        .map(parse_date)
        .transpose()?
        .unwrap_or(from + Duration::days(13));
    validate_range(from, to)?;
    let mut conn = state.pool.acquire().await?;
    let slots = bookings::event_slots(&mut conn, &event, host_tz, now, from, to, None).await?;
    Ok(Json(SlotsResponse {
        timezone: host.timezone,
        slots,
    }))
}

#[derive(Serialize)]
struct CreateBookingResponse {
    booking: BookingView,
    manage_token: String,
}

async fn create_booking(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    Json(input): Json<CreateBookingInput>,
) -> Result<(StatusCode, Json<CreateBookingResponse>), AppError> {
    let (booking, manage_token) =
        bookings::create_booking(&state, &slug, input, Utc::now()).await?;
    Ok((
        StatusCode::CREATED,
        Json(CreateBookingResponse {
            booking,
            manage_token,
        }),
    ))
}

async fn get_booking(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Result<Json<BookingView>, AppError> {
    Ok(Json(
        bookings::find_booking_view_by_token(&state.pool, &token).await?,
    ))
}

#[derive(Deserialize, Default)]
pub struct CancelInput {
    #[serde(default)]
    pub reason: Option<String>,
}

async fn cancel_booking(
    State(state): State<AppState>,
    Path(token): Path<String>,
    Json(body): Json<CancelInput>,
) -> Result<Json<BookingView>, AppError> {
    Ok(Json(
        bookings::cancel_booking_by_token(&state, &token, body.reason, Utc::now()).await?,
    ))
}

#[derive(Deserialize)]
pub struct RescheduleInput {
    pub start: DateTime<Utc>,
}

async fn reschedule_booking(
    State(state): State<AppState>,
    Path(token): Path<String>,
    Json(body): Json<RescheduleInput>,
) -> Result<Json<BookingView>, AppError> {
    Ok(Json(
        bookings::reschedule_booking(&state, &token, body.start, Utc::now()).await?,
    ))
}
