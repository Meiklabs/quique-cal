import { useCallback, useEffect, useState, type FormEvent } from 'react';
import { useNavigate } from 'react-router-dom';
import { api, ApiError } from '../../api';
import type { EventType, EventTypePayload } from '../../types';

const emptyForm: EventTypePayload = {
  slug: '',
  title: '',
  description: '',
  duration_minutes: 30,
  location: '',
  minimum_notice_minutes: 0,
  buffer_before_minutes: 0,
  buffer_after_minutes: 0,
  horizon_days: 60,
  is_active: true,
};

export function EventTypesPage() {
  const navigate = useNavigate();
  const [events, setEvents] = useState<EventType[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [form, setForm] = useState<EventTypePayload>(emptyForm);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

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
    api
      .get<EventType[]>('/admin/event-types', true)
      .then((data) => {
        setEvents(data);
        setError(null);
      })
      .catch(handleError)
      .finally(() => setLoading(false));
  }, [handleError]);

  useEffect(() => {
    load();
  }, [load]);

  function update<K extends keyof EventTypePayload>(key: K, value: EventTypePayload[K]) {
    setForm((current) => ({ ...current, [key]: value }));
  }

  async function submit(e: FormEvent) {
    e.preventDefault();
    setSaving(true);
    setError(null);
    setMessage(null);
    try {
      if (editingId) {
        await api.patch(`/admin/event-types/${editingId}`, form, true);
        setMessage('Tipo de evento actualizado.');
      } else {
        await api.post('/admin/event-types', form, true);
        setMessage('Tipo de evento creado.');
      }
      setForm(emptyForm);
      setEditingId(null);
      load();
    } catch (err) {
      handleError(err);
    } finally {
      setSaving(false);
    }
  }

  function startEdit(event: EventType) {
    setEditingId(event.id);
    setMessage(null);
    setForm({
      slug: event.slug,
      title: event.title,
      description: event.description,
      duration_minutes: event.duration_minutes,
      location: event.location,
      minimum_notice_minutes: event.minimum_notice_minutes,
      buffer_before_minutes: event.buffer_before_minutes,
      buffer_after_minutes: event.buffer_after_minutes,
      horizon_days: event.horizon_days,
      is_active: event.is_active,
    });
    window.scrollTo({ top: 0, behavior: 'smooth' });
  }

  function cancelEdit() {
    setEditingId(null);
    setForm(emptyForm);
  }

  async function remove(event: EventType) {
    if (!window.confirm(`¿Eliminar "${event.title}"?`)) return;
    setError(null);
    try {
      await api.del(`/admin/event-types/${event.id}`, true);
      if (editingId === event.id) cancelEdit();
      load();
    } catch (err) {
      handleError(err);
    }
  }

  async function copyLink(slug: string) {
    const url = `${window.location.origin}/book/${slug}`;
    try {
      await navigator.clipboard.writeText(url);
      setMessage('Enlace copiado al portapapeles.');
    } catch {
      window.prompt('Copia el enlace público:', url);
    }
  }

  return (
    <div>
      <div className="page-head">
        <h1>Tipos de evento</h1>
      </div>
      {error && <p className="error-text">{error}</p>}
      {message && <p className="ok-text">{message}</p>}

      <form className="card form" onSubmit={submit}>
        <h2>{editingId ? 'Editar tipo de evento' : 'Nuevo tipo de evento'}</h2>
        <div className="grid-2">
          <label>
            Título
            <input value={form.title} onChange={(e) => update('title', e.target.value)} required maxLength={120} />
          </label>
          <label>
            Slug (URL)
            <input
              value={form.slug}
              onChange={(e) => update('slug', e.target.value.toLowerCase())}
              required
              pattern="[a-z0-9]+(-[a-z0-9]+)*"
              title="Minúsculas, números y guiones"
              placeholder="consulta-inicial"
            />
          </label>
          <label>
            Duración (minutos)
            <input type="number" min={5} max={720} value={form.duration_minutes} onChange={(e) => update('duration_minutes', Number(e.target.value))} required />
          </label>
          <label>
            Ubicación
            <input value={form.location} onChange={(e) => update('location', e.target.value)} maxLength={200} placeholder="Oficina, videollamada…" />
          </label>
          <label>
            Aviso mínimo (minutos)
            <input type="number" min={0} max={43200} value={form.minimum_notice_minutes} onChange={(e) => update('minimum_notice_minutes', Number(e.target.value))} />
          </label>
          <label>
            Reservable hasta (días)
            <input type="number" min={1} max={365} value={form.horizon_days} onChange={(e) => update('horizon_days', Number(e.target.value))} />
          </label>
          <label>
            Margen antes (minutos)
            <input type="number" min={0} max={240} value={form.buffer_before_minutes} onChange={(e) => update('buffer_before_minutes', Number(e.target.value))} />
          </label>
          <label>
            Margen después (minutos)
            <input type="number" min={0} max={240} value={form.buffer_after_minutes} onChange={(e) => update('buffer_after_minutes', Number(e.target.value))} />
          </label>
        </div>
        <label>
          Descripción
          <textarea value={form.description} onChange={(e) => update('description', e.target.value)} rows={3} maxLength={5000} />
        </label>
        <label className="checkbox">
          <input type="checkbox" checked={form.is_active} onChange={(e) => update('is_active', e.target.checked)} />
          Activo (visible en la página pública)
        </label>
        <div className="row">
          <button type="submit" className="btn" disabled={saving}>
            {saving ? 'Guardando…' : editingId ? 'Guardar cambios' : 'Crear tipo de evento'}
          </button>
          {editingId && (
            <button type="button" className="btn ghost" onClick={cancelEdit}>
              Cancelar edición
            </button>
          )}
        </div>
      </form>

      {loading && events.length === 0 && <p className="muted">Cargando…</p>}
      {!loading && events.length === 0 && <p className="muted">Aún no hay tipos de evento. Crea el primero arriba.</p>}

      <div className="event-list">
        {events.map((event) => (
          <article key={event.id} className="card event-item">
            <div>
              <div className="row wrap">
                <strong>{event.title}</strong>
                <span className={event.is_active ? 'badge ok' : 'badge muted-badge'}>{event.is_active ? 'Activo' : 'Inactivo'}</span>
              </div>
              <div className="muted small">
                /book/{event.slug} · {event.duration_minutes} min · hasta {event.horizon_days} días
              </div>
              {event.description && <p className="muted small pre-line">{event.description}</p>}
            </div>
            <div className="row wrap">
              <button type="button" className="btn secondary small" onClick={() => copyLink(event.slug)}>
                Copiar enlace
              </button>
              <button type="button" className="btn secondary small" onClick={() => startEdit(event)}>
                Editar
              </button>
              <button type="button" className="btn danger small" onClick={() => remove(event)}>
                Eliminar
              </button>
            </div>
          </article>
        ))}
      </div>
    </div>
  );
}
