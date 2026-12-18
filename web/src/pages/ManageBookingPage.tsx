import { useCallback, useEffect, useState } from 'react';
import { useParams } from 'react-router-dom';
import { api } from '../api';
import { Brand } from '../components/Brand';
import { SlotPicker } from '../components/SlotPicker';
import { formatDateTime } from '../datetime';
import type { Booking, Slot } from '../types';

export function ManageBookingPage() {
  const { token = '' } = useParams();
  const [booking, setBooking] = useState<Booking | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [rescheduling, setRescheduling] = useState(false);
  const [reason, setReason] = useState('');
  const [busy, setBusy] = useState(false);
  const [refreshKey, setRefreshKey] = useState(0);

  const load = useCallback(() => {
    api
      .get<Booking>(`/public/bookings/${encodeURIComponent(token)}`)
      .then((data) => {
        setBooking(data);
        setLoadError(null);
      })
      .catch((err: Error) => setLoadError(err.message));
  }, [token]);

  useEffect(() => {
    load();
  }, [load]);

  async function cancel() {
    if (!window.confirm('¿Seguro que quieres cancelar esta reserva?')) return;
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const updated = await api.post<Booking>(`/public/bookings/${encodeURIComponent(token)}/cancel`, {
        reason: reason.trim() || null,
      });
      setBooking(updated);
      setNotice('La reserva ha sido cancelada.');
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setBusy(false);
    }
  }

  async function reschedule(slot: Slot) {
    setBusy(true);
    setError(null);
    setNotice(null);
    try {
      const updated = await api.post<Booking>(`/public/bookings/${encodeURIComponent(token)}/reschedule`, {
        start: slot.start,
      });
      setBooking(updated);
      setRescheduling(false);
      setNotice('La reserva ha sido reprogramada.');
    } catch (err) {
      setError((err as Error).message);
      setRefreshKey((k) => k + 1);
    } finally {
      setBusy(false);
    }
  }

  if (loadError) {
    return (
      <div className="page narrow">
        <Brand />
        <div className="card">
          <p className="error-text">{loadError}</p>
        </div>
      </div>
    );
  }

  if (!booking) {
    return (
      <div className="page narrow">
        <Brand />
        <p className="muted">Cargando…</p>
      </div>
    );
  }

  const confirmed = booking.status === 'confirmed';

  return (
    <div className="page narrow">
      <Brand />
      <div className="card">
        <span className={confirmed ? 'badge ok' : 'badge muted-badge'}>
          {confirmed ? 'Confirmada' : 'Cancelada'}
        </span>
        <h1>{booking.event_title}</h1>
        <p className="lead">{formatDateTime(booking.starts_at)}</p>
        <p className="muted">Duración: {booking.duration_minutes} minutos</p>
        {booking.location && <p className="muted">Ubicación: {booking.location}</p>}
        <p className="muted">
          Asistente: {booking.attendee_name} ({booking.attendee_email})
        </p>
        {booking.notes && <p className="muted pre-line">Notas: {booking.notes}</p>}
        {booking.cancellation_reason && <p className="muted">Motivo: {booking.cancellation_reason}</p>}
        {notice && <p className="ok-text">{notice}</p>}
        {error && <p className="error-text">{error}</p>}
      </div>

      {confirmed && (
        <div className="card">
          <h2>¿Necesitas cambios?</h2>
          {!rescheduling && (
            <div className="row">
              <button type="button" className="btn secondary" onClick={() => setRescheduling(true)} disabled={busy}>
                Reprogramar
              </button>
            </div>
          )}
          {rescheduling && (
            <div className="reschedule">
              <h3>Elige un nuevo horario</h3>
              <SlotPicker slug={booking.event_slug} selected={null} onSelect={reschedule} refreshKey={refreshKey} />
              <button type="button" className="btn ghost" onClick={() => setRescheduling(false)} disabled={busy}>
                Volver
              </button>
            </div>
          )}

          <hr />
          <h3>Cancelar reserva</h3>
          <label>
            Motivo (opcional)
            <input value={reason} onChange={(e) => setReason(e.target.value)} maxLength={500} />
          </label>
          <button type="button" className="btn danger" onClick={cancel} disabled={busy}>
            {busy ? 'Procesando…' : 'Cancelar reserva'}
          </button>
        </div>
      )}
    </div>
  );
}
