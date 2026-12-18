create extension if not exists btree_gist;

create table users (
    id uuid primary key default gen_random_uuid(),
    email text not null unique,
    name text not null,
    timezone text not null default 'UTC',
    password_hash text not null,
    created_at timestamptz not null default now()
);

create table sessions (
    id uuid primary key default gen_random_uuid(),
    user_id uuid not null references users(id) on delete cascade,
    token_hash text not null unique,
    expires_at timestamptz not null,
    created_at timestamptz not null default now()
);
create index sessions_user_id_idx on sessions(user_id);

create table event_types (
    id uuid primary key default gen_random_uuid(),
    owner_id uuid not null references users(id) on delete cascade,
    slug text not null unique,
    title text not null,
    description text not null default '',
    duration_minutes integer not null check (duration_minutes between 5 and 720),
    location text not null default '',
    minimum_notice_minutes integer not null default 0 check (minimum_notice_minutes >= 0),
    buffer_before_minutes integer not null default 0 check (buffer_before_minutes between 0 and 240),
    buffer_after_minutes integer not null default 0 check (buffer_after_minutes between 0 and 240),
    horizon_days integer not null default 60 check (horizon_days between 1 and 365),
    is_active boolean not null default true,
    created_at timestamptz not null default now(),
    updated_at timestamptz not null default now()
);

create table weekly_availability (
    id uuid primary key default gen_random_uuid(),
    user_id uuid not null references users(id) on delete cascade,
    weekday smallint not null check (weekday between 1 and 7),
    start_time time not null,
    end_time time not null,
    check (end_time > start_time)
);
create index weekly_availability_user_idx on weekly_availability(user_id);

create table availability_overrides (
    id uuid primary key default gen_random_uuid(),
    user_id uuid not null references users(id) on delete cascade,
    date date not null,
    closed boolean not null default false,
    start_time time,
    end_time time,
    check (
        (closed and start_time is null and end_time is null)
        or (not closed and start_time is not null and end_time is not null and end_time > start_time)
    )
);
create index availability_overrides_user_date_idx on availability_overrides(user_id, date);

create table bookings (
    id uuid primary key default gen_random_uuid(),
    event_type_id uuid not null references event_types(id),
    host_id uuid not null references users(id),
    starts_at timestamptz not null,
    ends_at timestamptz not null,
    reserved_range tstzrange not null,
    status text not null default 'confirmed' check (status in ('confirmed', 'cancelled')),
    attendee_name text not null,
    attendee_email text not null,
    attendee_timezone text not null default 'UTC',
    notes text not null default '',
    manage_token_hash text not null unique,
    sequence integer not null default 0,
    cancellation_reason text,
    cancelled_at timestamptz,
    created_at timestamptz not null default now(),
    updated_at timestamptz not null default now(),
    check (ends_at > starts_at),
    constraint bookings_no_overlap exclude using gist (host_id with =, reserved_range with &&) where (status = 'confirmed')
);
create index bookings_starts_at_idx on bookings(starts_at);
create index bookings_event_type_idx on bookings(event_type_id);

create table email_outbox (
    id bigserial primary key,
    to_email text not null,
    subject text not null,
    body_text text not null,
    ics_filename text,
    ics_content text,
    status text not null default 'pending' check (status in ('pending', 'sent', 'failed')),
    attempts integer not null default 0,
    next_attempt_at timestamptz not null default now(),
    last_error text,
    created_at timestamptz not null default now(),
    sent_at timestamptz
);
create index email_outbox_pending_idx on email_outbox(status, next_attempt_at);
