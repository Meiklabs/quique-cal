import { useCallback, useEffect, useState, type FormEvent, type KeyboardEvent } from 'react';
import { useNavigate } from 'react-router-dom';
import { api, ApiError } from '../../api';
import { todayInputValue } from '../../datetime';
import { TIMEZONES } from '../../timezones';
import type { Schedule, User, Window } from '../../types';

const DAYS: Array<[number, string]> = [
  [1, 'Lunes'],
  [2, 'Martes'],
  [3, 'Miércoles'],
  [4, 'Jueves'],
  [5, 'Viernes'],
  [6, 'Sábado'],
  [7, 'Domingo'],
];

type WeekState = Record<number, Window[]>;

function emptyWeek(): WeekState {
  return { 1: [], 2: [], 3: [], 4: [], 5: [], 6: [], 7: [] };
}

function weekFromSchedule(schedule: Schedule): WeekState {
  const week = emptyWeek();
  for (const rule of schedule.weekly) {
    (week[rule.weekday] ??= []).push({ start: rule.start.slice(0, 5), end: rule.end.slice(0, 5) });
  }
  return week;
}

export function AvailabilityPage() {
  const navigate = useNavigate();
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [schedule, setSchedule] = useState<Schedule | null>(null);
  const [week, setWeek] = useState<WeekState>(emptyWeek());
  const [name, setName] = useState('');
  const [timezone, setTimezone] = useState('');
  const [saving, setSaving] = useState(false);
  const [overrideDate, setOverrideDate] = useState(todayInputValue());
  const [overrideClosed, setOverrideClosed] = useState(true);
  const [overrideStart, setOverrideStart] = useState('09:00');
  const [overrideEnd, setOverrideEnd] = useState('13:00');

  const handleError = useCallback(
    (err: unknown) => {
      if (err instanceof ApiError && err.status === 401) {
        navigate('/admin/login', { replace: true });
        return;
      }
      setError((err as Error).message);
    },
    [navigate],
  );

  const load = useCallback(() => {
    setLoading(true);
    Promise.all([api.get<Schedule>('/admin/schedule', true), api.get<{ user: User }>('/admin/me', true)])
      .then(([scheduleData, me]) => {
        setSchedule(scheduleData);
        setWeek(weekFromSchedule(scheduleData));
        setName(me.user.name);
        setTimezone(me.user.timezone);
        setError(null);
      })
      .catch(handleError)
      .finally(() => setLoading(false));
  }, [handleError]);

  useEffect(() => {
    load();
  }, [load]);

  function updateWindow(day: number, index: number, field: 'start' | 'end', value: string) {
    setWeek((current) => ({
      ...current,
      [day]: (current[day] ?? []).map((window, i) => (i === index ? { ...window, [field]: value } : window)),
    }));
  }

  function addWindow(day: number) {
    setWeek((current) => ({ ...current, [day]: [...(current[day] ?? []), { start: '09:00', end: '17:00' }] }));
  }

  function removeWindow(day: number, index: number) {
    setWeek((current) => ({ ...current, [day]: (current[day] ?? []).filter((_, i) => i !== index) }));
  }

  function jumpByLetter(e: KeyboardEvent<HTMLSelectElement>) {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const letter = e.key.toLowerCase();
    if (letter.length !== 1 || letter < 'a' || letter > 'z') return;
    const matches = TIMEZONES.filter((tz) => tz.toLowerCase().startsWith(letter));
    if (matches.length === 0) return;
    e.preventDefault();
    setTimezone(matches[(matches.indexOf(timezone) + 1) % matches.length]);
  }

  async function saveWeekly() {
    setSaving(true);
    setError(null);
    setMessage(null);
    const rules = DAYS.flatMap(([day]) =>
      (week[day] ?? [])
        .filter((window) => window.start && window.end)
        .map((window) => ({ weekday: day, start: window.start, end: window.end })),
    );
    try {
      await api.put('/admin/schedule/weekly', { rules }, true);
      setMessage('Horario semanal guardado.');
      load();
    } catch (err) {
      handleError(err);
    } finally {
      setSaving(false);
    }
  }

  async function saveProfile(e: FormEvent) {
    e.preventDefault();
    setSaving(true);
    setError(null);
    setMessage(null);
    try {
      const res = await api.patch<{ user: User }>('/admin/me', { name, timezone }, true);
      setName(res.user.name);
      setTimezone(res.user.timezone);
      setMessage('Perfil guardado.');
      load();
    } catch (err) {
      handleError(err);
    } finally {
      setSaving(false);
    }
  }

  async function saveOverride(e: FormEvent) {
    e.preventDefault();
    setSaving(true);
    setError(null);
    setMessage(null);
    try {
      await api.put(
        `/admin/schedule/overrides/${overrideDate}`,
        { closed: overrideClosed, windows: overrideClosed ? [] : [{ start: overrideStart, end: overrideEnd }] },
        true,
      );
      setMessage('Excepción guardada.');
      load();
    } catch (err) {
      handleError(err);
    } finally {
      setSaving(false);
    }
  }

  async function deleteOverride(date: string) {
    setError(null);
    setMessage(null);
    try {
      await api.del(`/admin/schedule/overrides/${date}`, true);
      setMessage('Excepción eliminada.');
      load();
    } catch (err) {
      handleError(err);
    }
  }

  if (loading && !schedule) {
    return <p className="muted">Cargando…</p>;
  }

  return (
    <div>
      <div className="page-head">
        <h1>Disponibilidad</h1>
      </div>
      {error && <p className="error-text">{error}</p>}
      {message && <p className="ok-text">{message}</p>}

      <form className="card form" onSubmit={saveProfile}>
        <h2>Perfil</h2>
        <div className="grid-2">
          <label>
            Nombre visible
            <input value={name} onChange={(e) => setName(e.target.value)} required maxLength={100} />
          </label>
          <label>
            Zona horaria
            <select value={timezone} onChange={(e) => setTimezone(e.target.value)} onKeyDown={jumpByLetter} required>
              {!TIMEZONES.includes(timezone) && (
                <option value={timezone}>{timezone || 'Selecciona una zona horaria'}</option>
              )}
              {TIMEZONES.map((tz) => (
                <option key={tz} value={tz}>
                  {tz}
                </option>
              ))}
            </select>
          </label>
        </div>
        <div className="row">
          <button type="submit" className="btn secondary" disabled={saving}>
            Guardar perfil
          </button>
        </div>
      </form>

      <section className="card">
        <h2>Horario semanal</h2>
        <p className="muted small">Franjas en la zona horaria {schedule?.timezone ?? timezone}.</p>
        <div className="week-editor">
          {DAYS.map(([day, label]) => (
            <div key={day} className="week-row">
              <span className="week-day">{label}</span>
              <div className="week-windows">
                {(week[day] ?? []).length === 0 && <span className="muted small">Sin disponibilidad</span>}
                {(week[day] ?? []).map((window, index) => (
                  <div key={index} className="window-row">
                    <input type="time" value={window.start} onChange={(e) => updateWindow(day, index, 'start', e.target.value)} aria-label={`${label} inicio`} />
                    <span>–</span>
                    <input type="time" value={window.end} onChange={(e) => updateWindow(day, index, 'end', e.target.value)} aria-label={`${label} fin`} />
                    <button type="button" className="btn ghost small" onClick={() => removeWindow(day, index)}>
                      Quitar
                    </button>
                  </div>
                ))}
                <button type="button" className="btn ghost small" onClick={() => addWindow(day)}>
                  + Añadir franja
                </button>
              </div>
            </div>
          ))}
        </div>
        <div className="row">
          <button type="button" className="btn" onClick={saveWeekly} disabled={saving}>
            {saving ? 'Guardando…' : 'Guardar horario semanal'}
          </button>
        </div>
      </section>

      <section className="card">
        <h2>Excepciones por fecha</h2>
        <p className="muted small">Sustituyen el horario semanal de ese día o lo cierran por completo.</p>
        {schedule && schedule.overrides.length === 0 && <p className="muted small">No hay excepciones configuradas.</p>}
        <ul className="override-list">
          {schedule?.overrides.map((override) => (
            <li key={override.date}>
              <span>
                <strong>{override.date}</strong> ·{' '}
                {override.closed
                  ? 'Cerrado todo el día'
                  : override.windows.map((window) => `${window.start}–${window.end}`).join(', ')}
              </span>
              <button type="button" className="btn ghost small" onClick={() => deleteOverride(override.date)}>
                Quitar
              </button>
            </li>
          ))}
        </ul>
        <form className="form" onSubmit={saveOverride}>
          <h3>Añadir o reemplazar excepción</h3>
          <div className="grid-2">
            <label>
              Fecha
              <input type="date" value={overrideDate} onChange={(e) => setOverrideDate(e.target.value)} required />
            </label>
            <label className="checkbox">
              <input type="checkbox" checked={overrideClosed} onChange={(e) => setOverrideClosed(e.target.checked)} />
              Cerrado todo el día
            </label>
          </div>
          {!overrideClosed && (
            <div className="row wrap">
              <label>
                Desde
                <input type="time" value={overrideStart} onChange={(e) => setOverrideStart(e.target.value)} required />
              </label>
              <label>
                Hasta
                <input type="time" value={overrideEnd} onChange={(e) => setOverrideEnd(e.target.value)} required />
              </label>
            </div>
          )}
          <div className="row">
            <button type="submit" className="btn secondary" disabled={saving}>
              Guardar excepción
            </button>
          </div>
        </form>
      </section>
    </div>
  );
}
