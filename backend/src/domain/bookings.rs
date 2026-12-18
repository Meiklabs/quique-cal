use std::collections::HashSet;

use chrono::{DateTime, Duration, NaiveDate, NaiveTime, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgConnection, PgPool};
use uuid::Uuid;

use crate::auth::{self, UserRow};
use crate::domain::availability::parse_tz;
use crate::domain::ics::{IcsEvent, generate_ics};
use crate::domain::slots::{
    BusyRange, EventTypeRules, OverrideWindow, Slot, SlotParams, WeeklyRule, compute_slots,
    local_to_utc,
};
use crate::email::{IcsAttachment, OutgoingEmail, enqueue_email};
use crate::error::AppError;
use crate::state::AppState;

pub const EVENT_TYPE_COLUMNS: &str = "id, owner_id, slug, title, description, duration_minutes, location, minimum_notice_minutes, buffer_before_minutes, buffer_after_minutes, horizon_days, is_active, created_at, updated_at";
pub const BOOKING_COLUMNS: &str = "id, event_type_id, host_id, starts_at, ends_at, status, attendee_name, attendee_email, attendee_timezone, notes, manage_token_hash, sequence, cancellation_reason, created_at";
const BOOKING_VIEW_SELECT: &str = "SELECT b.id, b.event_type_id, e.slug AS event_slug, e.title AS event_title, e.duration_minutes, e.location, b.starts_at, b.ends_at, b.status, b.attendee_name, b.attendee_email, b.attendee_timezone, b.notes, b.cancellation_reason, b.created_at FROM bookings b JOIN event_types e ON e.id = b.event_type_id";

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct EventType {
    pub id: Uuid,
    pub owner_id: Uuid,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub duration_minutes: i32,
    pub location: String,
    pub minimum_notice_minutes: i32,
    pub buffer_before_minutes: i32,
    pub buffer_after_minutes: i32,
    pub horizon_days: i32,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl EventType {
    pub fn rules(&self) -> EventTypeRules {
        EventTypeRules {
            duration_minutes: self.duration_minutes,
            buffer_before_minutes: self.buffer_before_minutes,
            buffer_after_minutes: self.buffer_after_minutes,
            minimum_notice_minutes: self.minimum_notice_minutes,
            horizon_days: self.horizon_days,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct BookingRow {
    pub id: Uuid,
    pub event_type_id: Uuid,
    pub host_id: Uuid,
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
    pub status: String,
    pub attendee_name: String,
    pub attendee_email: String,
    pub attendee_timezone: String,
    pub notes: String,
    pub manage_token_hash: String,
    pub sequence: i32,
    pub cancellation_reason: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, FromRow)]
pub struct BookingView {
    pub id: Uuid,
    pub event_type_id: Uuid,
    pub event_slug: String,
    pub event_title: String,
    pub duration_minutes: i32,
    pub location: String,
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
    pub status: String,
    pub attendee_name: String,
    pub attendee_email: String,
    pub attendee_timezone: String,
    pub notes: String,
    pub cancellation_reason: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct CreateBookingInput {
    pub start: DateTime<Utc>,
    pub name: String,
    pub email: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub timezone: Option<String>,
}

#[derive(FromRow)]
struct WeeklyRow {
    weekday: i16,
    start_time: NaiveTime,
    end_time: NaiveTime,
}

#[derive(FromRow)]
pub struct OverrideRow {
    pub date: NaiveDate,
    pub closed: bool,
    pub start_time: Option<NaiveTime>,
    pub end_time: Option<NaiveTime>,
}

pub async fn load_weekly(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<WeeklyRule>, sqlx::Error> {
    let rows: Vec<WeeklyRow> = sqlx::query_as(
        "SELECT weekday, start_time, end_time FROM weekly_availability
         WHERE user_id = $1 ORDER BY weekday, start_time",
    )
    .bind(user_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| WeeklyRule {
            weekday: r.weekday,
            start: r.start_time,
            end: r.end_time,
        })
        .collect())
}

pub async fn load_override_rows(
    conn: &mut PgConnection,
    user_id: Uuid,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<OverrideRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT date, closed, start_time, end_time FROM availability_overrides
         WHERE user_id = $1 AND date BETWEEN $2 AND $3 ORDER BY date, start_time",
    )
    .bind(user_id)
    .bind(from)
    .bind(to)
    .fetch_all(&mut *conn)
    .await
}

pub async fn load_all_overrides(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Vec<OverrideRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT date, closed, start_time, end_time FROM availability_overrides
         WHERE user_id = $1 ORDER BY date, start_time",
    )
    .bind(user_id)
    .fetch_all(&mut *conn)
    .await
}

fn split_overrides(rows: &[OverrideRow]) -> (Vec<OverrideWindow>, HashSet<NaiveDate>) {
    let mut windows = Vec::new();
    let mut blocked = HashSet::new();
    for row in rows {
        if row.closed {
            blocked.insert(row.date);
        } else if let (Some(start), Some(end)) = (row.start_time, row.end_time) {
            windows.push(OverrideWindow {
                date: row.date,
                start,
                end,
            });
        }
    }
    (windows, blocked)
}

pub async fn load_busy(
    conn: &mut PgConnection,
    host_id: Uuid,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    exclude_booking: Option<Uuid>,
) -> Result<Vec<BusyRange>, sqlx::Error> {
    sqlx::query_as(
        "SELECT lower(reserved_range) AS range_start, upper(reserved_range) AS range_end
         FROM bookings
         WHERE host_id = $1 AND status = 'confirmed'
           AND reserved_range && tstzrange($2, $3, '[)')
           AND ($4::uuid IS NULL OR id <> $4)",
    )
    .bind(host_id)
    .bind(from)
    .bind(to)
    .bind(exclude_booking)
    .fetch_all(&mut *conn)
    .await
}

pub async fn event_slots(
    conn: &mut PgConnection,
    event: &EventType,
    host_tz: Tz,
    now: DateTime<Utc>,
    from: NaiveDate,
    to: NaiveDate,
    exclude_booking: Option<Uuid>,
) -> Result<Vec<Slot>, sqlx::Error> {
    let weekly = load_weekly(&mut *conn, event.owner_id).await?;
    let override_rows = load_override_rows(&mut *conn, event.owner_id, from, to).await?;
    let (overrides, blocked_dates) = split_overrides(&override_rows);
    let range_start = local_to_utc(host_tz, from.and_hms_opt(0, 0, 0).unwrap())
        .unwrap_or_else(|| from.and_hms_opt(0, 0, 0).unwrap().and_utc());
    let to_next = to.succ_opt().unwrap_or(to);
    let range_end = local_to_utc(host_tz, to_next.and_hms_opt(0, 0, 0).unwrap())
        .unwrap_or_else(|| to_next.and_hms_opt(0, 0, 0).unwrap().and_utc());
    let busy = load_busy(
        &mut *conn,
        event.owner_id,
        range_start,
        range_end,
        exclude_booking,
    )
    .await?;
    let rules = event.rules();
    let params = SlotParams {
        rules: &rules,
        host_tz,
        weekly: &weekly,
        overrides: &overrides,
        blocked_dates: &blocked_dates,
        busy: &busy,
        now,
        from,
        to,
    };
    Ok(compute_slots(&params))
}

fn validate_attendee(
    name: &str,
    email: &str,
    notes: &str,
) -> Result<(String, String, String), AppError> {
    let name = name.trim().to_string();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(AppError::BadRequest(
            "El nombre es obligatorio (máximo 100 caracteres).".into(),
        ));
    }
    let email = email.trim().to_lowercase();
    let valid_email = email.len() <= 254
        && !email.chars().any(|c| c.is_whitespace() || c.is_control())
        && email.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
        });
    if !valid_email {
        return Err(AppError::BadRequest("Introduce un email válido.".into()));
    }
    let notes = notes.trim().to_string();
    if notes.chars().count() > 2000 {
        return Err(AppError::BadRequest(
            "Las notas no pueden superar 2000 caracteres.".into(),
        ));
    }
    Ok((name, email, notes))
}

fn manage_url(state: &AppState, token: &str) -> String {
    format!(
        "{}/booking/manage/{}",
        state.config.app_url.trim_end_matches('/'),
        token
    )
}

pub async fn fetch_booking_view_by_id(pool: &PgPool, id: Uuid) -> Result<BookingView, AppError> {
    let view: BookingView = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{BOOKING_VIEW_SELECT} WHERE b.id = $1"
    )))
    .bind(id)
    .fetch_one(pool)
    .await?;
    Ok(view)
}

pub async fn find_booking_view_by_token(
    pool: &PgPool,
    token: &str,
) -> Result<BookingView, AppError> {
    let token_hash = auth::hash_token(token);
    let view: Option<BookingView> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{BOOKING_VIEW_SELECT} WHERE b.manage_token_hash = $1"
    )))
    .bind(&token_hash)
    .fetch_optional(pool)
    .await?;
    view.ok_or(AppError::NotFound)
}

pub async fn fetch_event_type(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<EventType>, AppError> {
    let event: Option<EventType> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {EVENT_TYPE_COLUMNS} FROM event_types WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(event)
}

pub async fn fetch_host(conn: &mut PgConnection, id: Uuid) -> Result<UserRow, AppError> {
    let host: UserRow = sqlx::query_as(
        "SELECT id, email, name, timezone, password_hash, created_at FROM users WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&mut *conn)
    .await?;
    Ok(host)
}

#[derive(Clone, Copy)]
enum ChangeKind {
    Created,
    Rescheduled,
    Cancelled,
}

fn format_when(utc: DateTime<Utc>, tz: Tz) -> String {
    utc.with_timezone(&tz)
        .format("%d/%m/%Y %H:%M %Z")
        .to_string()
}

fn build_emails(
    event: &EventType,
    host: &UserRow,
    host_tz: Tz,
    booking: &BookingRow,
    url: Option<&str>,
    change: ChangeKind,
    reason: Option<&str>,
    now: DateTime<Utc>,
) -> Vec<OutgoingEmail> {
    let when_start = format_when(booking.starts_at, host_tz);
    let when_end = booking
        .ends_at
        .with_timezone(&host_tz)
        .format("%H:%M %Z")
        .to_string();
    let location_line = if event.location.is_empty() {
        String::new()
    } else {
        format!("Ubicación: {}\n", event.location)
    };
    let manage_line = url
        .map(|u| format!("\nGestiona tu reserva (cancelar o reprogramar): {u}\n"))
        .unwrap_or_default();
    let reason_line = reason.map(|r| format!("Motivo: {r}\n")).unwrap_or_default();
    let (subject, intro) = match change {
        ChangeKind::Created => (
            format!("Reserva confirmada: {}", event.title),
            "Tu reserva ha sido confirmada.",
        ),
        ChangeKind::Rescheduled => (
            format!("Reserva reprogramada: {}", event.title),
            "Tu reserva ha sido reprogramada.",
        ),
        ChangeKind::Cancelled => (
            format!("Reserva cancelada: {}", event.title),
            "Tu reserva ha sido cancelada.",
        ),
    };

    let attendee_text = format!(
        "Hola {name},\n\n{intro}\n\n{title}\nFecha: {when_start} - {when_end} (hora del anfitrión)\n{location_line}Con: {host_name}\n{reason_line}{manage_line}\nUn saludo,\n{host_name}\n",
        name = booking.attendee_name,
        title = event.title,
        host_name = host.name,
    );

    let mut description = format!("{intro} {when_start} - {when_end}.");
    if !event.description.is_empty() {
        description.push('\n');
        description.push_str(&event.description);
    }
    let uid = format!("reserva-{}@quique-cal", booking.id);
    let ics = generate_ics(&IcsEvent {
        uid: &uid,
        sequence: booking.sequence,
        cancelled: matches!(change, ChangeKind::Cancelled),
        starts_at: booking.starts_at,
        ends_at: booking.ends_at,
        summary: &event.title,
        description: &description,
        location: &event.location,
        organizer_name: &host.name,
        organizer_email: &host.email,
        attendee_name: &booking.attendee_name,
        attendee_email: &booking.attendee_email,
        now,
    });

    let attendee_email = OutgoingEmail {
        to: booking.attendee_email.clone(),
        subject: subject.clone(),
        body_text: attendee_text,
        ics: Some(IcsAttachment {
            filename: "reserva.ics".to_string(),
            content: ics,
        }),
    };

    let host_text = format!(
        "Hola {host_name},\n\n{cambio}: {title}\nFecha: {when_start} - {when_end}\n{location_line}Asistente: {attendee_name} <{attendee_email}>\nNotas: {notes}\n{reason_line}{manage_line}\n",
        host_name = host.name,
        cambio = match change {
            ChangeKind::Created => "Nueva reserva",
            ChangeKind::Rescheduled => "Reserva reprogramada",
            ChangeKind::Cancelled => "Reserva cancelada",
        },
        title = event.title,
        attendee_name = booking.attendee_name,
        attendee_email = booking.attendee_email,
        notes = if booking.notes.is_empty() {
            "-"
        } else {
            booking.notes.as_str()
        },
    );
    let host_email = OutgoingEmail {
        to: host.email.clone(),
        subject: format!("{subject} ({})", booking.attendee_name),
        body_text: host_text,
        ics: None,
    };

    vec![attendee_email, host_email]
}

pub async fn create_booking(
    state: &AppState,
    slug: &str,
    input: CreateBookingInput,
    now: DateTime<Utc>,
) -> Result<(BookingView, String), AppError> {
    let (name, email, notes) = validate_attendee(&input.name, &input.email, &input.notes)?;
    let mut tx = state.pool.begin().await?;
    let event: EventType = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {EVENT_TYPE_COLUMNS} FROM event_types WHERE slug = $1 AND is_active = true"
    )))
    .bind(slug)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(AppError::NotFound)?;
    let host = fetch_host(&mut tx, event.owner_id).await?;
    let host_tz = parse_tz(&host.timezone)?;
    let local_date = input.start.with_timezone(&host_tz).date_naive();
    let slots = event_slots(
        &mut tx,
        &event,
        host_tz,
        now,
        local_date - Duration::days(1),
        local_date + Duration::days(1),
        None,
    )
    .await?;
    if !slots.iter().any(|s| s.start == input.start) {
        return Err(AppError::Conflict(
            "Ese horario ya no está disponible.".into(),
        ));
    }
    let ends_at = input.start + Duration::minutes(event.duration_minutes as i64);
    let attendee_timezone = input
        .timezone
        .as_deref()
        .and_then(|v| parse_tz(v).ok())
        .map(|t| t.name().to_string())
        .unwrap_or_else(|| "UTC".to_string());
    let token = auth::generate_token();
    let token_hash = auth::hash_token(&token);
    let booking_id: Uuid = sqlx::query_scalar(
        "INSERT INTO bookings
            (event_type_id, host_id, starts_at, ends_at, reserved_range, attendee_name, attendee_email, attendee_timezone, notes, manage_token_hash)
         VALUES
            ($1, $2, $3::timestamptz, $4::timestamptz,
             tstzrange($3::timestamptz - make_interval(mins => $5::int), $4::timestamptz + make_interval(mins => $6::int), '[)'),
             $7, $8, $9, $10, $11)
         RETURNING id",
    )
    .bind(event.id)
    .bind(host.id)
    .bind(input.start)
    .bind(ends_at)
    .bind(event.buffer_before_minutes)
    .bind(event.buffer_after_minutes)
    .bind(&name)
    .bind(&email)
    .bind(&attendee_timezone)
    .bind(&notes)
    .bind(&token_hash)
    .fetch_one(&mut *tx)
    .await?;

    let row = BookingRow {
        id: booking_id,
        event_type_id: event.id,
        host_id: host.id,
        starts_at: input.start,
        ends_at,
        status: "confirmed".to_string(),
        attendee_name: name,
        attendee_email: email,
        attendee_timezone,
        notes,
        manage_token_hash: token_hash,
        sequence: 0,
        cancellation_reason: None,
        created_at: now,
    };
    let url = manage_url(state, &token);
    for mail in build_emails(
        &event,
        &host,
        host_tz,
        &row,
        Some(&url),
        ChangeKind::Created,
        None,
        now,
    ) {
        enqueue_email(&mut tx, &mail).await?;
    }
    tx.commit().await?;
    let view = fetch_booking_view_by_id(&state.pool, booking_id).await?;
    Ok((view, token))
}

pub async fn cancel_booking_by_token(
    state: &AppState,
    token: &str,
    reason: Option<String>,
    now: DateTime<Utc>,
) -> Result<BookingView, AppError> {
    let token_hash = auth::hash_token(token);
    let row: Option<BookingRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {BOOKING_COLUMNS} FROM bookings WHERE manage_token_hash = $1"
    )))
    .bind(&token_hash)
    .fetch_optional(&state.pool)
    .await?;
    let row = row.ok_or(AppError::NotFound)?;
    cancel_booking_inner(state, row, Some(token), reason, now).await
}

pub async fn cancel_booking_by_id(
    state: &AppState,
    id: Uuid,
    reason: Option<String>,
    now: DateTime<Utc>,
) -> Result<BookingView, AppError> {
    let row: Option<BookingRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {BOOKING_COLUMNS} FROM bookings WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&state.pool)
    .await?;
    let row = row.ok_or(AppError::NotFound)?;
    cancel_booking_inner(state, row, None, reason, now).await
}

async fn cancel_booking_inner(
    state: &AppState,
    booking: BookingRow,
    token: Option<&str>,
    reason: Option<String>,
    now: DateTime<Utc>,
) -> Result<BookingView, AppError> {
    let reason = reason
        .map(|r| r.trim().to_string())
        .filter(|r| !r.is_empty());
    if reason.as_ref().is_some_and(|r| r.chars().count() > 500) {
        return Err(AppError::BadRequest(
            "El motivo no puede superar 500 caracteres.".into(),
        ));
    }
    let mut tx = state.pool.begin().await?;
    let sequence: i32 = sqlx::query_scalar(
        "UPDATE bookings
         SET status = 'cancelled', cancelled_at = $2, updated_at = $2, cancellation_reason = $3, sequence = sequence + 1
         WHERE id = $1 AND status = 'confirmed'
         RETURNING sequence",
    )
    .bind(booking.id)
    .bind(now)
    .bind(&reason)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::Conflict("La reserva ya está cancelada.".into()))?;

    let event = fetch_event_type(&mut tx, booking.event_type_id)
        .await?
        .ok_or(AppError::NotFound)?;
    let host = fetch_host(&mut tx, booking.host_id).await?;
    let host_tz = parse_tz(&host.timezone)?;
    let mut updated = booking.clone();
    updated.status = "cancelled".to_string();
    updated.sequence = sequence;
    updated.cancellation_reason = reason.clone();
    let url = token.map(|t| manage_url(state, t));
    for mail in build_emails(
        &event,
        &host,
        host_tz,
        &updated,
        url.as_deref(),
        ChangeKind::Cancelled,
        reason.as_deref(),
        now,
    ) {
        enqueue_email(&mut tx, &mail).await?;
    }
    tx.commit().await?;
    fetch_booking_view_by_id(&state.pool, booking.id).await
}

pub async fn reschedule_booking(
    state: &AppState,
    token: &str,
    new_start: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Result<BookingView, AppError> {
    let token_hash = auth::hash_token(token);
    let mut tx = state.pool.begin().await?;
    let booking: Option<BookingRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {BOOKING_COLUMNS} FROM bookings WHERE manage_token_hash = $1"
    )))
    .bind(&token_hash)
    .fetch_optional(&mut *tx)
    .await?;
    let booking = booking.ok_or(AppError::NotFound)?;
    if booking.status != "confirmed" {
        return Err(AppError::Conflict(
            "Una reserva cancelada no se puede reprogramar.".into(),
        ));
    }
    let event = fetch_event_type(&mut tx, booking.event_type_id)
        .await?
        .ok_or(AppError::NotFound)?;
    let host = fetch_host(&mut tx, booking.host_id).await?;
    let host_tz = parse_tz(&host.timezone)?;
    let local_date = new_start.with_timezone(&host_tz).date_naive();
    let slots = event_slots(
        &mut tx,
        &event,
        host_tz,
        now,
        local_date - Duration::days(1),
        local_date + Duration::days(1),
        Some(booking.id),
    )
    .await?;
    if !slots.iter().any(|s| s.start == new_start) {
        return Err(AppError::Conflict(
            "Ese horario ya no está disponible.".into(),
        ));
    }
    let new_end = new_start + Duration::minutes(event.duration_minutes as i64);
    let sequence: i32 = sqlx::query_scalar(
        "UPDATE bookings
         SET starts_at = $2::timestamptz,
             ends_at = $3::timestamptz,
             reserved_range = tstzrange($2::timestamptz - make_interval(mins => $4::int), $3::timestamptz + make_interval(mins => $5::int), '[)'),
             sequence = sequence + 1,
             updated_at = $6
         WHERE id = $1
         RETURNING sequence",
    )
    .bind(booking.id)
    .bind(new_start)
    .bind(new_end)
    .bind(event.buffer_before_minutes)
    .bind(event.buffer_after_minutes)
    .bind(now)
    .fetch_one(&mut *tx)
    .await?;

    let mut updated = booking.clone();
    updated.starts_at = new_start;
    updated.ends_at = new_end;
    updated.sequence = sequence;
    let url = manage_url(state, token);
    for mail in build_emails(
        &event,
        &host,
        host_tz,
        &updated,
        Some(&url),
        ChangeKind::Rescheduled,
        None,
        now,
    ) {
        enqueue_email(&mut tx, &mail).await?;
    }
    tx.commit().await?;
    fetch_booking_view_by_id(&state.pool, booking.id).await
}
