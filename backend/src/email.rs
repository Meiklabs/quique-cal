use lettre::message::header::ContentType;
use lettre::message::{Attachment, Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::AsyncSmtpTransport;
use lettre::{AsyncTransport, Message, Tokio1Executor};
use sqlx::FromRow;

use crate::config::Config;
use crate::state::AppState;

#[derive(Debug, Clone)]
pub struct IcsAttachment {
    pub filename: String,
    pub content: String,
}

#[derive(Debug, Clone)]
pub struct OutgoingEmail {
    pub to: String,
    pub subject: String,
    pub body_text: String,
    pub ics: Option<IcsAttachment>,
}

#[derive(Clone)]
pub enum Mailer {
    Console,
    Smtp {
        transport: AsyncSmtpTransport<Tokio1Executor>,
        from: Mailbox,
    },
}

impl Mailer {
    pub fn from_config(config: &Config) -> Result<Self, String> {
        let Some(url) = &config.smtp_url else {
            return Ok(Mailer::Console);
        };
        let transport = AsyncSmtpTransport::<Tokio1Executor>::from_url(url)
            .map_err(|e| format!("SMTP_URL inválido: {e}"))?
            .build();
        let from: Mailbox = config
            .mail_from
            .parse()
            .map_err(|e| format!("MAIL_FROM inválido: {e}"))?;
        Ok(Mailer::Smtp { transport, from })
    }

    pub async fn send(&self, email: &OutgoingEmail) -> Result<(), String> {
        match self {
            Mailer::Console => {
                tracing::info!(to = %email.to, subject = %email.subject, "correo (modo consola, no enviado)");
                Ok(())
            }
            Mailer::Smtp { transport, from } => {
                let to: Mailbox = email
                    .to
                    .parse()
                    .map_err(|e| format!("destinatario inválido: {e}"))?;
                let builder = Message::builder()
                    .from(from.clone())
                    .to(to)
                    .subject(email.subject.clone());
                let message = match &email.ics {
                    Some(ics) => {
                        let content_type = ContentType::parse("text/calendar; charset=utf-8")
                            .map_err(|e| format!("content-type inválido: {e}"))?;
                        let attachment = Attachment::new(ics.filename.clone())
                            .body(ics.content.clone(), content_type);
                        builder
                            .multipart(
                                MultiPart::mixed()
                                    .singlepart(SinglePart::plain(email.body_text.clone()))
                                    .singlepart(attachment),
                            )
                            .map_err(|e| format!("mensaje inválido: {e}"))?
                    }
                    None => builder
                        .header(ContentType::TEXT_PLAIN)
                        .body(email.body_text.clone())
                        .map_err(|e| format!("mensaje inválido: {e}"))?,
                };
                transport
                    .send(message)
                    .await
                    .map(|_| ())
                    .map_err(|e| format!("error SMTP: {e}"))
            }
        }
    }
}

pub async fn enqueue_email(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    email: &OutgoingEmail,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO email_outbox (to_email, subject, body_text, ics_filename, ics_content)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(&email.to)
    .bind(&email.subject)
    .bind(&email.body_text)
    .bind(email.ics.as_ref().map(|i| &i.filename))
    .bind(email.ics.as_ref().map(|i| &i.content))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[derive(FromRow)]
struct OutboxRow {
    id: i64,
    to_email: String,
    subject: String,
    body_text: String,
    ics_filename: Option<String>,
    ics_content: Option<String>,
    attempts: i32,
}

const MAX_ATTEMPTS: i32 = 5;

// shortcut: holds row locks during SMTP send; move to claim-then-send if mail latency hurts booking throughput.
pub async fn process_outbox_once(state: &AppState) -> Result<usize, sqlx::Error> {
    let mut tx = state.pool.begin().await?;
    let rows: Vec<OutboxRow> = sqlx::query_as(
        "SELECT id, to_email, subject, body_text, ics_filename, ics_content, attempts
         FROM email_outbox
         WHERE status = 'pending' AND next_attempt_at <= now()
         ORDER BY id
         LIMIT 20
         FOR UPDATE SKIP LOCKED",
    )
    .fetch_all(&mut *tx)
    .await?;

    for row in &rows {
        let email = OutgoingEmail {
            to: row.to_email.clone(),
            subject: row.subject.clone(),
            body_text: row.body_text.clone(),
            ics: match (&row.ics_filename, &row.ics_content) {
                (Some(filename), Some(content)) => Some(IcsAttachment {
                    filename: filename.clone(),
                    content: content.clone(),
                }),
                _ => None,
            },
        };
        match state.mailer.send(&email).await {
            Ok(()) => {
                sqlx::query(
                    "UPDATE email_outbox
                     SET status = 'sent', sent_at = now(), attempts = attempts + 1, last_error = null
                     WHERE id = $1",
                )
                .bind(row.id)
                .execute(&mut *tx)
                .await?;
            }
            Err(err) => {
                let attempts = row.attempts + 1;
                let give_up = attempts >= MAX_ATTEMPTS;
                let backoff_minutes = attempts * attempts * 5;
                sqlx::query(
                    "UPDATE email_outbox
                     SET attempts = $2,
                         status = CASE WHEN $3 THEN 'failed' ELSE 'pending' END,
                         last_error = $4,
                         next_attempt_at = now() + make_interval(mins => $5::int)
                     WHERE id = $1",
                )
                .bind(row.id)
                .bind(attempts)
                .bind(give_up)
                .bind(&err)
                .bind(backoff_minutes)
                .execute(&mut *tx)
                .await?;
                if give_up {
                    tracing::error!(outbox_id = row.id, error = %err, "correo descartado tras varios intentos");
                }
            }
        }
    }
    tx.commit().await?;
    Ok(rows.len())
}

pub fn spawn_worker(state: AppState) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(5));
        loop {
            ticker.tick().await;
            if let Err(err) = process_outbox_once(&state).await {
                tracing::error!(error = %err, "fallo procesando la cola de correo");
            }
        }
    });
}
