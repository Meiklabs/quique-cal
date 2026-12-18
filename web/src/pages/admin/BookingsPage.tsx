import { useCallback, useEffect, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { api, ApiError } from '../../api';
import { formatDateTime } from '../../datetime';
import type { Booking } from '../../types';

export function BookingsPage() {
  const navigate = useNavigate();
  const [bookings, setBookings] = useState<Booking[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(() => {
    setLoading(true);
    api
      .get<Booking[]>('/admin/bookings', true)
      .then((data) => {
        setBookings(data);
        setError(null);
      })
      .catch((err: unknown) => {
        if (err instanceof ApiError && err.status === 401) {
          navigate('/admin/login', { replace: true });
          return;
        }
        setError((err as Error).message);
      })
      .finally(() => setLoading(false));
  }, [navigate]);

  useEffect(() => {
    load();
  }, [load]);

  async function cancelBooking(booking: Booking) {
    const reason = window.prompt('Motivo de la cancelación (opcional):', '');
    if (reason === null) return;
    try {
      await api.post(`/admin/bookings/${booking.id}/cancel`, { reason: reason || null }, true);
      await load();
    } catch (err) {
      setError((err as Error).message);
    }
  }

  return (
    <div>
      <div className="page-head">
        <h1>Reservas</h1>
        <button type="button" className="btn secondary small" onClick={load} disabled={loading}>
          Actualizar
        </button>
      </div>
      {error && <p className="error-text">{error}</p>}
      {loading && bookings.length === 0 && <p className="muted">Cargando…</p>}
      {!loading && bookings.length === 0 && <p className="muted">Todavía no hay reservas.</p>}
      <div className="booking-list">
        {bookings.map((booking) => (
          <article key={booking.id} className="card booking-item">
            <div className="booking-main">
              <div className="booking-when">{formatDateTime(booking.starts_at)}</div>
              <div>
                <strong>{booking.event_title}</strong>
                <div className="muted small">
                  {booking.attendee_name} · {booking.attendee_email}
                </div>
                {booking.notes && <div className="muted small pre-line">Notas: {booking.notes}</div>}
                {booking.cancellation_reason && (
                  <div className="muted small">Motivo: {booking.cancellation_reason}</div>
                )}
              </div>
            </div>
            <div className="booking-actions">
              <span className={booking.status === 'confirmed' ? 'badge ok' : 'badge muted-badge'}>
                {booking.status === 'confirmed' ? 'Confirmada' : 'Cancelada'}
              </span>
              {booking.status === 'confirmed' && (
                <button type="button" className="btn danger small" onClick={() => cancelBooking(booking)}>
                  Cancelar
                </button>
              )}
            </div>
          </article>
        ))}
      </div>
    </div>
  );
}
