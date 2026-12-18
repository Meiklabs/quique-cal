use std::collections::BTreeMap;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use chrono::{NaiveDate, NaiveTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use crate::auth::{self, CurrentUser, UserRow};
use crate::domain::availability::{
    fmt_time, parse_date, parse_time, parse_tz, sort_and_check_overlaps,
};
use crate::domain::bookings::{self, BookingView, EventType};
use crate::error::AppError;
use crate::routes::public::CancelInput;
use crate::state::AppState;

#[derive(Deserialize)]
pub struct LoginInput {
    pub email: String,
    pub password: String,
}

fn user_json(user: &UserRow) -> serde_json::Value {
    json!({
        "id": user.id,
        "email": user.email,
        "name": user.name,
        "timezone": user.timezone,
    })
}

fn set_cookie(response: &mut Response, value: &str) -> Result<(), AppError> {
    response.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(value).map_err(AppError::internal)?,
    );
    Ok(())
}

pub async fn login(
    State(state): State<AppState>,
    Json(input): Json<LoginInput>,
) -> Result<Response, AppError> {
    let email = input.email.trim().to_lowercase();
    let user: Option<UserRow> = sqlx::query_as(
        "SELECT id, email, name, timezone, password_hash, created_at FROM users WHERE email = $1",
    )
    .bind(&email)
    .fetch_optional(&state.pool)
    .await?;
    let Some(user) = user else {
        return Err(AppError::Unauthorized);
    };
    let password = input.password;
    let hash = user.password_hash.clone();
    let valid = tokio::task::spawn_blocking(move || auth::verify_password(&password, &hash))
        .await
        .unwrap_or(false);
    if !valid {
        return Err(AppError::Unauthorized);
    }
    let token = auth::generate_token();
    let token_hash = auth::hash_token(&token);
    let ttl_days = state.config.session_ttl_days;
    sqlx::query(
        "INSERT INTO sessions (user_id, token_hash, expires_at)
         VALUES ($1, $2, now() + make_interval(days => $3::int))",
    )
    .bind(user.id)
    .bind(&token_hash)
    .bind(ttl_days as i32)
    .execute(&state.pool)
    .await?;
    let cookie = auth::session_cookie(&token, ttl_days * 86_400, state.config.cookie_secure);
    let mut response = Json(json!({ "user": user_json(&user) })).into_response();
    set_cookie(&mut response, &cookie)?;
    Ok(response)
}

pub async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    if let Some(token) = auth::cookie_value(&headers, auth::SESSION_COOKIE) {
        let token_hash = auth::hash_token(&token);
        sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
            .bind(&token_hash)
            .execute(&state.pool)
            .await?;
    }
    let mut response = Json(json!({ "ok": true })).into_response();
    set_cookie(
        &mut response,
        &auth::clear_cookie(state.config.cookie_secure),
    )?;
    Ok(response)
}

pub async fn me(Extension(user): Extension<CurrentUser>) -> Json<serde_json::Value> {
    Json(json!({
        "user": {
            "id": user.id,
            "email": user.email,
            "name": user.name,
            "timezone": user.timezone,
        }
    }))
}

#[derive(Deserialize)]
pub struct UpdateMeInput {
    pub name: Option<String>,
    pub timezone: Option<String>,
}

pub async fn update_me(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Json(input): Json<UpdateMeInput>,
) -> Result<Json<serde_json::Value>, AppError> {
    let name = match input.name {
        Some(value) => {
            let value = value.trim().to_string();
            if value.is_empty() || value.chars().count() > 100 {
                return Err(AppError::BadRequest("Nombre inválido.".into()));
            }
            value
        }
        None => user.name.clone(),
    };
    let timezone = match input.timezone {
        Some(value) => parse_tz(&value)?.name().to_string(),
        None => user.timezone.clone(),
    };
    sqlx::query("UPDATE users SET name = $1, timezone = $2 WHERE id = $3")
        .bind(&name)
        .bind(&timezone)
        .bind(user.id)
        .execute(&state.pool)
        .await?;
    Ok(Json(json!({
        "user": {
            "id": user.id,
            "email": user.email,
            "name": name,
            "timezone": timezone,
        }
    })))
}

#[derive(Serialize)]
struct WindowDto {
    start: String,
    end: String,
}

#[derive(Serialize)]
struct WeeklyDto {
    weekday: i16,
    start: String,
    end: String,
}

#[derive(Serialize)]
struct OverrideDto {
    date: NaiveDate,
    closed: bool,
    windows: Vec<WindowDto>,
}

#[derive(Serialize)]
pub struct ScheduleResponse {
    timezone: String,
    weekly: Vec<WeeklyDto>,
    overrides: Vec<OverrideDto>,
}

pub async fn get_schedule(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
) -> Result<Json<ScheduleResponse>, AppError> {
    let mut conn = state.pool.acquire().await?;
    let weekly = bookings::load_weekly(&mut conn, user.id).await?;
    let rows = bookings::load_all_overrides(&mut conn, user.id).await?;

    let mut grouped: BTreeMap<NaiveDate, (bool, Vec<WindowDto>)> = BTreeMap::new();
    for row in rows {
        let entry = grouped.entry(row.date).or_insert((false, Vec::new()));
        if row.closed {
            entry.0 = true;
        } else if let (Some(start), Some(end)) = (row.start_time, row.end_time) {
            entry.1.push(WindowDto {
                start: fmt_time(start),
                end: fmt_time(end),
            });
        }
    }
    let overrides = grouped
        .into_iter()
        .map(|(date, (closed, windows))| OverrideDto {
            date,
            closed,
            windows: if closed { Vec::new() } else { windows },
        })
        .collect();

    Ok(Json(ScheduleResponse {
        timezone: user.timezone,
        weekly: weekly
            .into_iter()
            .map(|w| WeeklyDto {
                weekday: w.weekday,
                start: fmt_time(w.start),
                end: fmt_time(w.end),
            })
            .collect(),
        overrides,
    }))
}

#[derive(Deserialize)]
pub struct WeeklyInput {
    pub rules: Vec<RuleInput>,
}

#[derive(Deserialize)]
pub struct RuleInput {
    pub weekday: i16,
    pub start: String,
    pub end: String,
}

pub async fn put_weekly(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Json(input): Json<WeeklyInput>,
) -> Result<StatusCode, AppError> {
    let mut rules: Vec<(i16, NaiveTime, NaiveTime)> = Vec::with_capacity(input.rules.len());
    for rule in &input.rules {
        if !(1..=7).contains(&rule.weekday) {
            return Err(AppError::BadRequest(
                "weekday debe estar entre 1 (lunes) y 7 (domingo).".into(),
            ));
        }
        let start = parse_time(&rule.start)?;
        let end = parse_time(&rule.end)?;
        if end <= start {
            return Err(AppError::BadRequest(
                "La hora final debe ser posterior a la inicial.".into(),
            ));
        }
        rules.push((rule.weekday, start, end));
    }
    if rules.len() > 100 {
        return Err(AppError::BadRequest("Demasiadas franjas horarias.".into()));
    }
    for weekday in 1..=7i16 {
        let mut day: Vec<(NaiveTime, NaiveTime)> = rules
            .iter()
            .filter(|(d, _, _)| *d == weekday)
            .map(|(_, s, e)| (*s, *e))
            .collect();
        sort_and_check_overlaps(&mut day, "Las franjas de un mismo día no pueden solaparse.")?;
    }
    let mut tx = state.pool.begin().await?;
    sqlx::query("DELETE FROM weekly_availability WHERE user_id = $1")
        .bind(user.id)
        .execute(&mut *tx)
        .await?;
    for (weekday, start, end) in &rules {
        sqlx::query(
            "INSERT INTO weekly_availability (user_id, weekday, start_time, end_time)
             VALUES ($1, $2, $3, $4)",
        )
        .bind(user.id)
        .bind(weekday)
        .bind(start)
        .bind(end)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct WindowInput {
    pub start: String,
    pub end: String,
}

#[derive(Deserialize)]
pub struct OverrideInput {
    pub closed: bool,
    #[serde(default)]
    pub windows: Vec<WindowInput>,
}

pub async fn put_override(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Path(date_raw): Path<String>,
    Json(input): Json<OverrideInput>,
) -> Result<StatusCode, AppError> {
    let date = parse_date(&date_raw)?;
    let mut windows: Vec<(NaiveTime, NaiveTime)> = Vec::new();
    if !input.closed {
        for window in &input.windows {
            let start = parse_time(&window.start)?;
            let end = parse_time(&window.end)?;
            if end <= start {
                return Err(AppError::BadRequest(
                    "La hora final debe ser posterior a la inicial.".into(),
                ));
            }
            windows.push((start, end));
        }
        if windows.is_empty() {
            return Err(AppError::BadRequest(
                "Añade al menos una franja o marca el día como cerrado.".into(),
            ));
        }
        sort_and_check_overlaps(&mut windows, "Las franjas no pueden solaparse.")?;
    }
    let mut tx = state.pool.begin().await?;
    sqlx::query("DELETE FROM availability_overrides WHERE user_id = $1 AND date = $2")
        .bind(user.id)
        .bind(date)
        .execute(&mut *tx)
        .await?;
    if input.closed {
        sqlx::query(
            "INSERT INTO availability_overrides (user_id, date, closed) VALUES ($1, $2, true)",
        )
        .bind(user.id)
        .bind(date)
        .execute(&mut *tx)
        .await?;
    } else {
        for (start, end) in &windows {
            sqlx::query(
                "INSERT INTO availability_overrides (user_id, date, closed, start_time, end_time)
                 VALUES ($1, $2, false, $3, $4)",
            )
            .bind(user.id)
            .bind(date)
            .bind(start)
            .bind(end)
            .execute(&mut *tx)
            .await?;
        }
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn delete_override(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Path(date_raw): Path<String>,
) -> Result<StatusCode, AppError> {
    let date = parse_date(&date_raw)?;
    sqlx::query("DELETE FROM availability_overrides WHERE user_id = $1 AND date = $2")
        .bind(user.id)
        .bind(date)
        .execute(&state.pool)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct EventTypeInput {
    pub slug: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub duration_minutes: i32,
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub minimum_notice_minutes: i32,
    #[serde(default)]
    pub buffer_before_minutes: i32,
    #[serde(default)]
    pub buffer_after_minutes: i32,
    #[serde(default = "default_horizon")]
    pub horizon_days: i32,
    #[serde(default = "default_true")]
    pub is_active: bool,
}

#[derive(Deserialize, Default)]
pub struct EventTypePatch {
    pub slug: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub duration_minutes: Option<i32>,
    pub location: Option<String>,
    pub minimum_notice_minutes: Option<i32>,
    pub buffer_before_minutes: Option<i32>,
    pub buffer_after_minutes: Option<i32>,
    pub horizon_days: Option<i32>,
    pub is_active: Option<bool>,
}

fn default_horizon() -> i32 {
    60
}

fn default_true() -> bool {
    true
}

struct EventTypeFields {
    slug: String,
    title: String,
    description: String,
    duration_minutes: i32,
    location: String,
    minimum_notice_minutes: i32,
    buffer_before_minutes: i32,
    buffer_after_minutes: i32,
    horizon_days: i32,
    is_active: bool,
}

fn validate_event_type(fields: EventTypeFields) -> Result<EventTypeFields, AppError> {
    let slug = fields.slug.trim().to_string();
    let slug_ok = !slug.is_empty()
        && slug.len() <= 80
        && !slug.starts_with('-')
        && !slug.ends_with('-')
        && slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !slug_ok {
        return Err(AppError::BadRequest(
            "El slug debe usar minúsculas, números y guiones (por ejemplo, 'consulta-inicial')."
                .into(),
        ));
    }
    let title = fields.title.trim().to_string();
    if title.is_empty() || title.chars().count() > 120 {
        return Err(AppError::BadRequest(
            "El título es obligatorio (máximo 120 caracteres).".into(),
        ));
    }
    let description = fields.description.trim().to_string();
    if description.chars().count() > 5000 {
        return Err(AppError::BadRequest(
            "La descripción no puede superar 5000 caracteres.".into(),
        ));
    }
    let location = fields.location.trim().to_string();
    if location.chars().count() > 200 {
        return Err(AppError::BadRequest(
            "La ubicación no puede superar 200 caracteres.".into(),
        ));
    }
    if !(5..=720).contains(&fields.duration_minutes) {
        return Err(AppError::BadRequest(
            "La duración debe estar entre 5 y 720 minutos.".into(),
        ));
    }
    if !(0..=43200).contains(&fields.minimum_notice_minutes) {
        return Err(AppError::BadRequest(
            "El aviso mínimo debe estar entre 0 y 43200 minutos.".into(),
        ));
    }
    if !(0..=240).contains(&fields.buffer_before_minutes)
        || !(0..=240).contains(&fields.buffer_after_minutes)
    {
        return Err(AppError::BadRequest(
            "Los márgenes deben estar entre 0 y 240 minutos.".into(),
        ));
    }
    if !(1..=365).contains(&fields.horizon_days) {
        return Err(AppError::BadRequest(
            "El horizonte de reserva debe estar entre 1 y 365 días.".into(),
        ));
    }
    Ok(EventTypeFields {
        slug,
        title,
        description,
        location,
        ..fields
    })
}

impl From<EventTypeInput> for EventTypeFields {
    fn from(input: EventTypeInput) -> Self {
        EventTypeFields {
            slug: input.slug,
            title: input.title,
            description: input.description,
            duration_minutes: input.duration_minutes,
            location: input.location,
            minimum_notice_minutes: input.minimum_notice_minutes,
            buffer_before_minutes: input.buffer_before_minutes,
            buffer_after_minutes: input.buffer_after_minutes,
            horizon_days: input.horizon_days,
            is_active: input.is_active,
        }
    }
}

pub async fn list_event_types(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
) -> Result<Json<Vec<EventType>>, AppError> {
    let events: Vec<EventType> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {} FROM event_types WHERE owner_id = $1 ORDER BY created_at DESC",
        bookings::EVENT_TYPE_COLUMNS
    )))
    .bind(user.id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(events))
}

pub async fn get_event_type(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Path(id): Path<Uuid>,
) -> Result<Json<EventType>, AppError> {
    let event: Option<EventType> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {} FROM event_types WHERE id = $1 AND owner_id = $2",
        bookings::EVENT_TYPE_COLUMNS
    )))
    .bind(id)
    .bind(user.id)
    .fetch_optional(&state.pool)
    .await?;
    event.map(Json).ok_or(AppError::NotFound)
}

pub async fn create_event_type(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Json(input): Json<EventTypeInput>,
) -> Result<(StatusCode, Json<EventType>), AppError> {
    let fields = validate_event_type(input.into())?;
    let event: EventType = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO event_types
            (owner_id, slug, title, description, duration_minutes, location, minimum_notice_minutes, buffer_before_minutes, buffer_after_minutes, horizon_days, is_active)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
         RETURNING {}",
        bookings::EVENT_TYPE_COLUMNS
    )))
    .bind(user.id)
    .bind(&fields.slug)
    .bind(&fields.title)
    .bind(&fields.description)
    .bind(fields.duration_minutes)
    .bind(&fields.location)
    .bind(fields.minimum_notice_minutes)
    .bind(fields.buffer_before_minutes)
    .bind(fields.buffer_after_minutes)
    .bind(fields.horizon_days)
    .bind(fields.is_active)
    .fetch_one(&state.pool)
    .await?;
    Ok((StatusCode::CREATED, Json(event)))
}

pub async fn update_event_type(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Path(id): Path<Uuid>,
    Json(patch): Json<EventTypePatch>,
) -> Result<Json<EventType>, AppError> {
    let existing: Option<EventType> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {} FROM event_types WHERE id = $1 AND owner_id = $2",
        bookings::EVENT_TYPE_COLUMNS
    )))
    .bind(id)
    .bind(user.id)
    .fetch_optional(&state.pool)
    .await?;
    let existing = existing.ok_or(AppError::NotFound)?;
    let fields = validate_event_type(EventTypeFields {
        slug: patch.slug.unwrap_or(existing.slug),
        title: patch.title.unwrap_or(existing.title),
        description: patch.description.unwrap_or(existing.description),
        duration_minutes: patch.duration_minutes.unwrap_or(existing.duration_minutes),
        location: patch.location.unwrap_or(existing.location),
        minimum_notice_minutes: patch
            .minimum_notice_minutes
            .unwrap_or(existing.minimum_notice_minutes),
        buffer_before_minutes: patch
            .buffer_before_minutes
            .unwrap_or(existing.buffer_before_minutes),
        buffer_after_minutes: patch
            .buffer_after_minutes
            .unwrap_or(existing.buffer_after_minutes),
        horizon_days: patch.horizon_days.unwrap_or(existing.horizon_days),
        is_active: patch.is_active.unwrap_or(existing.is_active),
    })?;
    let event: EventType = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE event_types
         SET slug = $3, title = $4, description = $5, duration_minutes = $6, location = $7,
             minimum_notice_minutes = $8, buffer_before_minutes = $9, buffer_after_minutes = $10,
             horizon_days = $11, is_active = $12, updated_at = now()
         WHERE id = $1 AND owner_id = $2
         RETURNING {}",
        bookings::EVENT_TYPE_COLUMNS
    )))
    .bind(id)
    .bind(user.id)
    .bind(&fields.slug)
    .bind(&fields.title)
    .bind(&fields.description)
    .bind(fields.duration_minutes)
    .bind(&fields.location)
    .bind(fields.minimum_notice_minutes)
    .bind(fields.buffer_before_minutes)
    .bind(fields.buffer_after_minutes)
    .bind(fields.horizon_days)
    .bind(fields.is_active)
    .fetch_one(&state.pool)
    .await?;
    Ok(Json(event))
}

pub async fn delete_event_type(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    let result = sqlx::query("DELETE FROM event_types WHERE id = $1 AND owner_id = $2")
        .bind(id)
        .bind(user.id)
        .execute(&state.pool)
        .await?;
    if result.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_bookings(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
) -> Result<Json<Vec<BookingView>>, AppError> {
    let bookings: Vec<BookingView> = sqlx::query_as(
        "SELECT b.id, b.event_type_id, e.slug AS event_slug, e.title AS event_title, e.duration_minutes, e.location,
                b.starts_at, b.ends_at, b.status, b.attendee_name, b.attendee_email, b.attendee_timezone, b.notes,
                b.cancellation_reason, b.created_at
         FROM bookings b JOIN event_types e ON e.id = b.event_type_id
         WHERE e.owner_id = $1
         ORDER BY b.starts_at DESC
         LIMIT 500",
    )
    .bind(user.id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(bookings))
}

pub async fn admin_cancel_booking(
    State(state): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Path(id): Path<Uuid>,
    Json(body): Json<CancelInput>,
) -> Result<Json<BookingView>, AppError> {
    let owner: Option<Uuid> = sqlx::query_scalar(
        "SELECT e.owner_id FROM bookings b JOIN event_types e ON e.id = b.event_type_id WHERE b.id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?;
    if owner != Some(user.id) {
        return Err(AppError::NotFound);
    }
    let view = bookings::cancel_booking_by_id(&state, id, body.reason, Utc::now()).await?;
    Ok(Json(view))
}
