import { useEffect, useState, type FormEvent } from 'react';
import { Link, useParams } from 'react-router-dom';
import { api, ApiError } from '../api';
import { Brand } from '../components/Brand';
import { SlotPicker } from '../components/SlotPicker';
import { formatDateTime } from '../datetime';
import type { Booking, PublicEventType, Slot } from '../types';

interface BookingResult {
  booking: Booking;
  manage_token: string;
}

export function BookPage() {
  const { slug = '' } = useParams();
  const [event, setEvent] = useState<PublicEventType | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [slot, setSlot] = useState<Slot | null>(null);
  const [name, setName] = useState('');
  const [email, setEmail] = useState('');
  const [notes, setNotes] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [formError, setFormError] = useState<string | null>(null);
  const [refreshKey, setRefreshKey] = useState(0);
  const [result, setResult] = useState<BookingResult | null>(null);

  useEffect(() => {
    let alive = true;
    api
      .get<PublicEventType>(`/public/event-types/${encodeURIComponent(slug)}`)
      .then((data) => {
        if (alive) setEvent(data);
      })
      .catch((err: Error) => {
        if (alive) setLoadError(err.message);
      });
    return () => {
      alive = false;
    };
  }, [slug]);

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (!slot) return;
    setSubmitting(true);
    setFormError(null);
    try {
      const data = await api.post<BookingResult>(
        `/public/event-types/${encodeURIComponent(slug)}/bookings`,
        {
          start: slot.start,
          name,
          email,
          notes,
          timezone: Intl.DateTimeFormat().resolvedOptions().timeZone,
        },
      );
      setResult(data);
    } catch (err) {
      const apiError = err as ApiError;
      setFormError(apiError.message);
      if (apiError.status === 409) {
        setSlot(null);
        setRefreshKey((k) => k + 1);
      }
    } finally {
      setSubmitting(false);
    }
  }

  if (result) {
    const { booking, manage_token } = result;
    return (
      <div className="page narrow">
        <Brand />
        <div className="card">
          <span className="badge ok">Reserva confirmada</span>
          <h1>{booking.event_title}</h1>
          <p className="lead">{formatDateTime(booking.starts_at)}</p>
          <p className="muted">Duración: {booking.duration_minutes} minutos</p>
          {booking.location && <p className="muted">Ubicación: {booking.location}</p>}
          <p className="muted">
            A nombre de {booking.attendee_name} ({booking.attendee_email})
          </p>
          <p>Te hemos enviado la confirmación por correo con una invitación de calendario.</p>
          <Link className="btn" to={`/booking/manage/${manage_token}`}>
            Gestionar o cancelar mi reserva
          </Link>
        </div>
      </div>
    );
  }

  if (loadError) {
    return (
      <div className="page narrow">
        <Brand />
        <div className="card">
          <p className="error-text">{loadError}</p>
          <p className="muted">Comprueba el enlace o pide uno nuevo al anfitrión.</p>
        </div>
      </div>
    );
  }

  if (!event) {
    return (
      <div className="page narrow">
        <Brand />
        <p className="muted">Cargando…</p>
      </div>
    );
  }

  return (
    <div className="page narrow">
      <Brand />
      <div className="card">
        <p className="eyebrow">{event.host_name}</p>
        <h1>{event.title}</h1>
        <p className="lead">
          {event.duration_minutes} minutos
          {event.location ? ` · ${event.location}` : ''}
        </p>
        {event.description && <p className="muted pre-line">{event.description}</p>}
      </div>

      <div className="card">
        <h2>Elige fecha y hora</h2>
        <p className="muted small">Horarios mostrados en tu zona horaria local.</p>
        <SlotPicker slug={event.slug} selected={slot?.start ?? null} onSelect={setSlot} refreshKey={refreshKey} />

        {slot && (
          <form className="form" onSubmit={submit}>
            <h3>{formatDateTime(slot.start)}</h3>
            <label>
              Nombre
              <input value={name} onChange={(e) => setName(e.target.value)} required maxLength={100} autoComplete="name" />
            </label>
            <label>
              Email
              <input type="email" value={email} onChange={(e) => setEmail(e.target.value)} required maxLength={254} autoComplete="email" />
            </label>
            <label>
              Notas (opcional)
              <textarea value={notes} onChange={(e) => setNotes(e.target.value)} rows={3} maxLength={2000} />
            </label>
            {formError && <p className="error-text">{formError}</p>}
            <button type="submit" className="btn" disabled={submitting}>
              {submitting ? 'Reservando…' : 'Confirmar reserva'}
            </button>
          </form>
        )}
      </div>
    </div>
  );
}
