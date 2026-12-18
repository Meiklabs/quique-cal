# Quique Cal

Alternativa propia a Cal.diy: backend en **Rust (axum + sqlx + PostgreSQL)** y frontend en **React + Vite + TypeScript**, pensado para desplegar el frontend en **AWS Amplify Hosting** y la API en contenedor (App Runner / ECS Fargate) con RDS PostgreSQL.

## Funcionalidad (MVP)

- Un administrador y página pública de reserva (`/book/{slug}`).
- Tipos de evento: duración, descripción, ubicación, aviso mínimo, márgenes antes/después y horizonte de días.
- Disponibilidad semanal por franjas, excepciones por fecha (cerrado o franjas propias) y zona horaria IANA.
- Cálculo de huecos en UTC respetando cambios de horario de verano.
- Reservar, cancelar y reprogramar con enlace de gestión por token (solo se guarda su hash).
- Invitaciones `.ics` (REQUEST/CANCEL) y avisos por correo mediante cola transaccional (`email_outbox`).
- Reservas concurrentes protegidas por una restricción de exclusión de PostgreSQL (`btree_gist` + `tstzrange`).
- Sesión de administración con cookie `HttpOnly`, `SameSite=Lax` y contraseñas Argon2id.

Fuera de alcance por ahora: múltiples usuarios, equipos, sincronización con Google Calendar/CalDAV, recordatorios programados, pagos, rate limiting y recuperación de contraseña.

## Estructura

```
backend/            API Rust (axum, sqlx, lettre)
  migrations/       Esquema PostgreSQL
  src/domain/       Lógica pura: huecos, ICS, reservas
  src/routes/       Rutas públicas y de administración
  tests/api.rs      Prueba de integración de extremo a extremo
web/                React + Vite + TypeScript
docker-compose.yml  PostgreSQL + API + frontend (nginx)
```

## Arranque rápido con Docker

```bash
docker compose up --build
```

- Web: http://localhost:3000
- API directa: http://localhost:8080/health
- Admin: http://localhost:3000/admin/login (`admin@example.com` / `changeme123` por defecto; cámbialo con `ADMIN_PASSWORD=... docker compose up --build`)

Los correos se registran en el log del contenedor `api` si no se define `SMTP_URL`.

## Desarrollo local

```bash
# 1. Base de datos (puerto 55496 para evitar rangos excluidos de Windows)
docker compose up -d db

# 2. API
cd backend
cp .env.example .env          # ya apunta a localhost:55496
cargo run                     # escucha en http://localhost:8080

# 3. Frontend (proxy /api -> 8080)
cd ../web
npm install
npm run dev                   # http://localhost:5173
```

Al primer arranque, si no hay usuarios, se crea el administrador con `ADMIN_EMAIL`, `ADMIN_PASSWORD`, `ADMIN_NAME` y `ADMIN_TIMEZONE`.

## Pruebas

```bash
cd backend
cargo test                    # unitarias: huecos, DST, ICS, validaciones

# Integración (necesita PostgreSQL)
docker exec quique-cal-db-1 psql -U quique -d quique_cal -c "CREATE DATABASE quique_cal_test"  # una vez
$env:TEST_DATABASE_URL = "postgresql://quique:quique@localhost:55496/quique_cal_test"            # PowerShell
cargo test
```

La prueba de integración recrea el esquema `public` de la base de pruebas en cada ejecución. No la apuntes a una base con datos.

## API

Públicas:

| Método | Ruta | Descripción |
|---|---|---|
| GET | `/api/public/event-types/{slug}` | Datos del tipo de evento y anfitrión |
| GET | `/api/public/event-types/{slug}/slots?from=YYYY-MM-DD&to=YYYY-MM-DD` | Huecos disponibles (máx. 63 días) |
| POST | `/api/public/event-types/{slug}/bookings` | Crear reserva; devuelve `booking` y `manage_token` |
| GET | `/api/public/bookings/{token}` | Consultar reserva |
| POST | `/api/public/bookings/{token}/cancel` | Cancelar (`{"reason": "..."}` opcional) |
| POST | `/api/public/bookings/{token}/reschedule` | Reprogramar (`{"start": "RFC3339"}`) |

Administración (sesión + cabecera `X-CSRF: 1` en mutaciones):

| Método | Ruta | Descripción |
|---|---|---|
| POST | `/api/admin/login` / `/api/admin/logout` | Iniciar / cerrar sesión |
| GET / PATCH | `/api/admin/me` | Perfil (nombre, zona horaria) |
| GET | `/api/admin/schedule` | Horario semanal y excepciones |
| PUT | `/api/admin/schedule/weekly` | Reemplazar horario semanal |
| PUT / DELETE | `/api/admin/schedule/overrides/{date}` | Crear/reemplazar o quitar excepción |
| GET / POST | `/api/admin/event-types` | Listar / crear tipo de evento |
| GET / PATCH / DELETE | `/api/admin/event-types/{id}` | Ver / editar / eliminar |
| GET | `/api/admin/bookings` | Últimas 500 reservas |
| POST | `/api/admin/bookings/{id}/cancel` | Cancelar reserva |

## Variables de entorno (backend)

| Variable | Obligatoria | Descripción |
|---|---|---|
| `DATABASE_URL` | Sí | URL PostgreSQL |
| `PORT` | No (8080) | Puerto HTTP |
| `APP_URL` | No | URL pública del frontend; se usa para CORS y enlaces en correos. Admite varias separadas por comas |
| `COOKIE_SECURE` | No (true) | `false` solo en HTTP local |
| `ADMIN_EMAIL`, `ADMIN_PASSWORD`, `ADMIN_NAME`, `ADMIN_TIMEZONE` | Solo primer arranque | Crean el administrador inicial |
| `SMTP_URL` | No | p. ej. `smtps://usuario:clave@email-smtp.eu-west-1.amazonaws.com:465`. Sin ella, correos en modo consola |
| `MAIL_FROM` | No | Remitente verificado en SES |
| `SESSION_TTL_DAYS` | No (14) | Duración de la sesión |

## Despliegue en AWS

1. **Frontend en AWS Amplify (Gen 3)**: conecta el repositorio con Root directory `web`. La configuración de build y el fallback SPA están en `amplify.jsonc` (raíz del repo): instala y compila en `web`, publica `dist` y sirve `index.html` para las rutas del cliente (`/book/*`, `/booking/manage/*`, `/admin/*`). Define la variable de entorno `VITE_API_URL=https://<url-de-la-api>` en `production`; se incrusta en build, así que hay que redesplegar después de cambiarla.
2. **API en AWS Lambda (imagen de contenedor)**: construye `backend/Dockerfile.lambda` con `docker buildx build --platform linux/amd64 --provenance=false --sbom=false -f Dockerfile.lambda -t <ecr>/quique-cal-lambda:latest --push backend`, crea la función desde esa imagen en la VPC por defecto (subredes públicas + security group con salida al RDS) y habilita una Function URL pública (`AuthType=NONE`, `InvokeMode=BUFFERED`, timeout 30 s). Variables: `DATABASE_URL`, `APP_URL=https://<url-de-amplify>`, `COOKIE_SECURE=true`, `ADMIN_*` (solo el primer arranque), `MAIL_FROM`, `SMTP_URL` opcional y `RUST_LOG`. Health check: `GET /health`. Las migraciones se ejecutan solas al arrancar. También puede desplegarse como contenedor HTTP con `backend/Dockerfile` en ECS Fargate.
3. **RDS PostgreSQL 17** en subred privada, cifrado y con backups automáticos. La extensión `btree_gist` se crea en la primera migración (es trusted en PostgreSQL 13+). La API accede por la misma VPC con el security group del servicio.
4. **Amazon SES** para los correos; verifica el dominio y usa el endpoint SMTP con credenciales SMTP de SES. Sin `SMTP_URL`, los correos se registran en el log y se marcan como enviados (el worker de la cola se reactiva en cada invocación de Lambda).
5. **Sesión entre sitios**: con `COOKIE_SECURE=true` la cookie `qc_session` se emite como `SameSite=None; Secure`, de modo que el frontend en `*.amplify.app` puede usarla con `credentials: 'include'` contra la URL de Lambda/API. `APP_URL` debe listar el origen exacto del frontend para CORS. Si prefieres `SameSite=Lax`, sirve frontend y API bajo el mismo dominio registrable (p. ej. `app.tudominio.com` y `api.tudominio.com`).

## Notas de diseño

- `bookings.reserved_range` incluye los márgenes del tipo de evento; la restricción `bookings_no_overlap` impide solapamientos aunque dos peticiones compitan a la vez.
- La comprobación de un hueco al reservar/reprogramar pasa por la misma función pura que calcula la disponibilidad (`domain/slots.rs`), así que no se puede reservar fuera de horario.
- `shortcut`: la cola de correo mantiene el bloqueo de fila durante el envío SMTP; si la latencia del correo afecta al rendimiento, separar en dos pasos (reclamar y enviar).
- `shortcut`: el panel asume un único administrador; el esquema ya incluye `owner_id`/`host_id` para ampliar a varios usuarios.
