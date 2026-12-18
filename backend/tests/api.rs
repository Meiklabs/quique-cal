use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use chrono::DateTime;
use quique_cal::config::Config;
use quique_cal::state::AppState;
use quique_cal::{build_state, email, ensure_admin, routes, run_migrations};
use serde_json::{Value, json};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use tower::ServiceExt;

const ADMIN_EMAIL: &str = "admin@example.com";
const ADMIN_PASSWORD: &str = "supersecret123";

fn test_config(database_url: String) -> Config {
    Config {
        database_url,
        port: 0,
        app_url: "http://localhost:5173".into(),
        cookie_secure: false,
        admin_email: Some(ADMIN_EMAIL.into()),
        admin_name: "Quique".into(),
        admin_password: Some(ADMIN_PASSWORD.into()),
        admin_timezone: "UTC".into(),
        smtp_url: None,
        mail_from: "Quique Cal <no-reply@example.com>".into(),
        session_ttl_days: 14,
    }
}

fn request(
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    csrf: bool,
    body: Option<Value>,
) -> Request<Body> {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(cookie) = cookie {
        builder = builder.header("cookie", cookie);
    }
    if csrf {
        builder = builder.header("x-csrf", "1");
    }
    match body {
        Some(body) => builder
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    }
}

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, HeaderMap, Value) {
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, headers, value)
}

fn session_cookie(headers: &HeaderMap) -> String {
    headers
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find_map(|v| {
            let first = v.split(';').next()?;
            first.starts_with("qc_session=").then(|| first.to_string())
        })
        .expect("session cookie")
}

async fn prepare() -> Option<(PgPool, Router, AppState)> {
    let database_url = match std::env::var("TEST_DATABASE_URL") {
        Ok(url) => url,
        Err(_) => {
            eprintln!("TEST_DATABASE_URL no definida; se omite la prueba de integración.");
            return None;
        }
    };
    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&database_url)
        .await
        .expect("conectar a la base de datos de pruebas");
    sqlx::query("DROP SCHEMA public CASCADE")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("CREATE SCHEMA public")
        .execute(&pool)
        .await
        .unwrap();
    run_migrations(&pool).await.expect("migraciones");
    let config = test_config(database_url);
    ensure_admin(&pool, &config).await.expect("admin inicial");
    let state = build_state(pool.clone(), config).expect("estado");
    let app = routes::build_router(state.clone());
    Some((pool, app, state))
}

#[tokio::test]
async fn full_booking_flow() {
    let Some((pool, app, state)) = prepare().await else {
        return;
    };

    let (status, _, _) = send(&app, request(Method::GET, "/health", None, false, None)).await;
    assert_eq!(status, StatusCode::OK);

    let (status, _, _) = send(
        &app,
        request(Method::GET, "/api/admin/me", None, false, None),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let bad_login = json!({ "email": ADMIN_EMAIL, "password": "incorrecta" });
    let (status, _, _) = send(
        &app,
        request(
            Method::POST,
            "/api/admin/login",
            None,
            false,
            Some(bad_login),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let login = json!({ "email": ADMIN_EMAIL, "password": ADMIN_PASSWORD });
    let (status, headers, body) = send(
        &app,
        request(Method::POST, "/api/admin/login", None, false, Some(login)),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["user"]["timezone"], "UTC");
    let set_cookie = headers
        .get("set-cookie")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(set_cookie.contains("HttpOnly"));
    assert!(set_cookie.contains("SameSite=Lax"));
    let cookie = session_cookie(&headers);

    let (status, _, body) = send(
        &app,
        request(Method::GET, "/api/admin/me", Some(&cookie), false, None),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["user"]["name"], "Quique");

    // Las mutaciones de administración exigen la cabecera CSRF.
    let event_input = json!({
        "slug": "consulta-demo",
        "title": "Consulta de demostración",
        "description": "Primera visita",
        "duration_minutes": 30,
        "location": "Videollamada",
        "minimum_notice_minutes": 0,
        "horizon_days": 30
    });
    let (status, _, _) = send(
        &app,
        request(
            Method::POST,
            "/api/admin/event-types",
            Some(&cookie),
            false,
            Some(event_input.clone()),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _, event) = send(
        &app,
        request(
            Method::POST,
            "/api/admin/event-types",
            Some(&cookie),
            true,
            Some(event_input.clone()),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let event_id = event["id"].as_str().unwrap().to_string();
    assert_eq!(event["slug"], "consulta-demo");

    let invalid_event = json!({ "slug": "mal", "title": "Mal", "duration_minutes": 1 });
    let (status, _, _) = send(
        &app,
        request(
            Method::POST,
            "/api/admin/event-types",
            Some(&cookie),
            true,
            Some(invalid_event),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _, _) = send(
        &app,
        request(
            Method::POST,
            "/api/admin/event-types",
            Some(&cookie),
            true,
            Some(event_input),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let rules: Vec<Value> = (1..=7)
        .map(|weekday| json!({ "weekday": weekday, "start": "00:00", "end": "23:59" }))
        .collect();
    let (status, _, _) = send(
        &app,
        request(
            Method::PUT,
            "/api/admin/schedule/weekly",
            Some(&cookie),
            true,
            Some(json!({ "rules": rules })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, _, schedule) = send(
        &app,
        request(
            Method::GET,
            "/api/admin/schedule",
            Some(&cookie),
            false,
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(schedule["weekly"].as_array().unwrap().len(), 7);
    assert_eq!(schedule["timezone"], "UTC");

    let (status, _, public_event) = send(
        &app,
        request(
            Method::GET,
            "/api/public/event-types/consulta-demo",
            None,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(public_event["host_name"], "Quique");
    assert_eq!(public_event["duration_minutes"], 30);

    let slots_uri = "/api/public/event-types/consulta-demo/slots";
    let (status, _, slots) = send(&app, request(Method::GET, slots_uri, None, false, None)).await;
    assert_eq!(status, StatusCode::OK);
    let available = slots["slots"].as_array().unwrap().clone();
    assert!(available.len() >= 4, "debería haber horarios disponibles");
    let start_one = available[0]["start"].as_str().unwrap().to_string();
    let start_two = available[1]["start"].as_str().unwrap().to_string();

    let booking_payload = |start: &str| {
        json!({
            "start": start,
            "name": "Ana Pérez",
            "email": "ana@example.com",
            "notes": "Primera consulta",
            "timezone": "Europe/Madrid"
        })
    };
    let booking_path = "/api/public/event-types/consulta-demo/bookings";

    // Dos solicitudes concurrentes por el mismo horario: la restricción de exclusión deja ganar solo a una.
    let first = send(
        &app,
        request(
            Method::POST,
            booking_path,
            None,
            false,
            Some(booking_payload(&start_one)),
        ),
    );
    let second = send(
        &app,
        request(
            Method::POST,
            booking_path,
            None,
            false,
            Some(booking_payload(&start_one)),
        ),
    );
    let (r1, r2) = tokio::join!(first, second);
    let statuses = [r1.0, r2.0];
    assert!(
        statuses.contains(&StatusCode::CREATED),
        "una reserva debe crearse: {statuses:?}"
    );
    assert!(
        statuses.contains(&StatusCode::CONFLICT),
        "la otra debe chocar: {statuses:?}"
    );
    let winner = if r1.0 == StatusCode::CREATED {
        r1.2
    } else {
        r2.2
    };
    let manage_token = winner["manage_token"].as_str().unwrap().to_string();
    assert_eq!(winner["booking"]["status"], "confirmed");
    assert_eq!(winner["booking"]["attendee_email"], "ana@example.com");
    assert!(manage_token.len() >= 32);

    let (status, _, second_booking) = send(
        &app,
        request(
            Method::POST,
            booking_path,
            None,
            false,
            Some(booking_payload(&start_two)),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let second_id = second_booking["booking"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let (status, _, slots_after) =
        send(&app, request(Method::GET, slots_uri, None, false, None)).await;
    assert_eq!(status, StatusCode::OK);
    let start_values: Vec<&str> = slots_after["slots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["start"].as_str().unwrap())
        .collect();
    assert!(!start_values.contains(&start_one.as_str()));
    assert!(!start_values.contains(&start_two.as_str()));

    // La cola contiene confirmación para el asistente y aviso para el anfitrión.
    let outbox_rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM email_outbox WHERE status = 'pending'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(outbox_rows, 4);
    assert_eq!(email::process_outbox_once(&state).await.unwrap(), 4);
    let sent_rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM email_outbox WHERE status = 'sent'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(sent_rows, 4);
    let ics_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM email_outbox WHERE ics_content IS NOT NULL AND ics_content LIKE '%METHOD:REQUEST%'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(ics_rows, 2);

    let (status, _, viewed) = send(
        &app,
        request(
            Method::GET,
            &format!("/api/public/bookings/{manage_token}"),
            None,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(viewed["event_title"], "Consulta de demostración");

    let (status, _, _) = send(
        &app,
        request(
            Method::GET,
            "/api/public/bookings/no-existe",
            None,
            false,
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Reprogramar a un horario libre.
    let free_start = slots_after["slots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["start"].as_str().unwrap().to_string())
        .find(|s| s != &start_one && s != &start_two)
        .expect("debe quedar algún horario libre");
    let (status, _, rescheduled) = send(
        &app,
        request(
            Method::POST,
            &format!("/api/public/bookings/{manage_token}/reschedule"),
            None,
            false,
            Some(json!({ "start": free_start })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "respuesta: {rescheduled}");
    assert_eq!(rescheduled["starts_at"], free_start.as_str());

    let (status, _, cancelled) = send(
        &app,
        request(
            Method::POST,
            &format!("/api/public/bookings/{manage_token}/cancel"),
            None,
            false,
            Some(json!({ "reason": "Cambio de planes" })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(cancelled["status"], "cancelled");
    assert_eq!(cancelled["cancellation_reason"], "Cambio de planes");

    let (status, _, _) = send(
        &app,
        request(
            Method::POST,
            &format!("/api/public/bookings/{manage_token}/cancel"),
            None,
            false,
            Some(json!({})),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, _, _) = send(
        &app,
        request(
            Method::POST,
            &format!("/api/public/bookings/{manage_token}/reschedule"),
            None,
            false,
            Some(json!({ "start": start_one })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // El horario liberado vuelve a ofrecerse.
    let (status, _, slots_freed) =
        send(&app, request(Method::GET, slots_uri, None, false, None)).await;
    assert_eq!(status, StatusCode::OK);
    let freed_values: Vec<&str> = slots_freed["slots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["start"].as_str().unwrap())
        .collect();
    assert!(freed_values.contains(&free_start.as_str()));

    let pending_after: i64 =
        sqlx::query_scalar("SELECT count(*) FROM email_outbox WHERE status = 'pending'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(pending_after, 4);
    assert_eq!(email::process_outbox_once(&state).await.unwrap(), 4);

    // Panel de administración: listar y cancelar.
    let (status, _, list) = send(
        &app,
        request(
            Method::GET,
            "/api/admin/bookings",
            Some(&cookie),
            false,
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list.as_array().unwrap().len(), 2);

    let (status, _, admin_cancelled) = send(
        &app,
        request(
            Method::POST,
            &format!("/api/admin/bookings/{second_id}/cancel"),
            Some(&cookie),
            true,
            Some(json!({})),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(admin_cancelled["status"], "cancelled");

    let (status, _, _) = send(
        &app,
        request(
            Method::POST,
            "/api/admin/bookings/00000000-0000-0000-0000-000000000000/cancel",
            Some(&cookie),
            true,
            Some(json!({})),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Cerrar un día mediante excepción lo elimina de los huecos; al quitarla vuelve.
    let day = DateTime::parse_from_rfc3339(&start_one)
        .unwrap()
        .date_naive();
    let day_str = day.format("%Y-%m-%d").to_string();
    let day_slots_uri = format!("{slots_uri}?from={day_str}&to={day_str}");
    let (status, _, before_close) = send(
        &app,
        request(Method::GET, &day_slots_uri, None, false, None),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!before_close["slots"].as_array().unwrap().is_empty());

    let (status, _, _) = send(
        &app,
        request(
            Method::PUT,
            &format!("/api/admin/schedule/overrides/{day_str}"),
            Some(&cookie),
            true,
            Some(json!({ "closed": true, "windows": [] })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _, closed_slots) = send(
        &app,
        request(Method::GET, &day_slots_uri, None, false, None),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(closed_slots["slots"].as_array().unwrap().is_empty());

    let (status, _, _) = send(
        &app,
        request(
            Method::DELETE,
            &format!("/api/admin/schedule/overrides/{day_str}"),
            Some(&cookie),
            true,
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _, reopened_slots) = send(
        &app,
        request(Method::GET, &day_slots_uri, None, false, None),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!reopened_slots["slots"].as_array().unwrap().is_empty());

    // No se puede borrar un tipo de evento con reservas; uno sin reservas sí.
    let (status, _, _) = send(
        &app,
        request(
            Method::DELETE,
            &format!("/api/admin/event-types/{event_id}"),
            Some(&cookie),
            true,
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, _, temp_event) = send(
        &app,
        request(
            Method::POST,
            "/api/admin/event-types",
            Some(&cookie),
            true,
            Some(json!({ "slug": "temporal", "title": "Temporal", "duration_minutes": 15 })),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(temp_event["horizon_days"], 60);
    let temp_id = temp_event["id"].as_str().unwrap();
    let (status, _, _) = send(
        &app,
        request(
            Method::DELETE,
            &format!("/api/admin/event-types/{temp_id}"),
            Some(&cookie),
            true,
            None,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // Logout invalida la sesión.
    let (status, _, _) = send(
        &app,
        request(
            Method::POST,
            "/api/admin/logout",
            Some(&cookie),
            true,
            Some(json!({})),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = send(
        &app,
        request(Method::GET, "/api/admin/me", Some(&cookie), false, None),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}
