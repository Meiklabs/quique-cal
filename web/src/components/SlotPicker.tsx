import { useEffect, useMemo, useState } from 'react';
import { api } from '../api';
import { dayKey, formatDayShort, formatTime } from '../datetime';
import type { Slot, SlotsResponse } from '../types';

interface Props {
  slug: string;
  selected: string | null;
  onSelect: (slot: Slot) => void;
  refreshKey?: number;
}

function groupByDay(slots: Slot[]): Map<string, Slot[]> {
  const grouped = new Map<string, Slot[]>();
  for (const slot of slots) {
    const key = dayKey(slot.start);
    const list = grouped.get(key) ?? [];
    list.push(slot);
    grouped.set(key, list);
  }
  return grouped;
}

export function SlotPicker({ slug, selected, onSelect, refreshKey = 0 }: Props) {
  const [slots, setSlots] = useState<Slot[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [activeDay, setActiveDay] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    setLoading(true);
    api
      .get<SlotsResponse>(`/public/event-types/${encodeURIComponent(slug)}/slots`)
      .then((res) => {
        if (!alive) return;
        setSlots(res.slots);
        setError(null);
        setActiveDay((current) => {
          const groups = groupByDay(res.slots);
          if (current && groups.has(current)) return current;
          return res.slots.length > 0 ? dayKey(res.slots[0].start) : null;
        });
      })
      .catch((err: Error) => {
        if (alive) setError(err.message);
      })
      .finally(() => {
        if (alive) setLoading(false);
      });
    return () => {
      alive = false;
    };
  }, [slug, refreshKey]);

  const grouped = useMemo(() => groupByDay(slots), [slots]);

  if (loading) return <p className="muted">Cargando horarios…</p>;
  if (error) return <p className="error-text">{error}</p>;
  if (slots.length === 0) return <p className="muted">No hay horarios disponibles en los próximos días.</p>;

  const days = Array.from(grouped.keys());
  const daySlots = activeDay ? (grouped.get(activeDay) ?? []) : [];

  return (
    <div className="slot-picker">
      <div className="day-tabs" role="tablist" aria-label="Días disponibles">
        {days.map((day) => (
          <button
            key={day}
            type="button"
            role="tab"
            aria-selected={day === activeDay}
            className={day === activeDay ? 'day-tab active' : 'day-tab'}
            onClick={() => setActiveDay(day)}
          >
            {formatDayShort(day)}
          </button>
        ))}
      </div>
      <div className="slot-grid">
        {daySlots.map((slot) => (
          <button
            key={slot.start}
            type="button"
            className={selected === slot.start ? 'slot active' : 'slot'}
            aria-pressed={selected === slot.start}
            onClick={() => onSelect(slot)}
          >
            {formatTime(slot.start)}
          </button>
        ))}
      </div>
    </div>
  );
}
