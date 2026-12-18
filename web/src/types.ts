export interface PublicEventType {
  slug: string;
  title: string;
  description: string;
  duration_minutes: number;
  location: string;
  host_name: string;
  timezone: string;
}

export interface Slot {
  start: string;
  end: string;
}

export interface SlotsResponse {
  timezone: string;
  slots: Slot[];
}

export interface Booking {
  id: string;
  event_type_id: string;
  event_slug: string;
  event_title: string;
  duration_minutes: number;
  location: string;
  starts_at: string;
  ends_at: string;
  status: 'confirmed' | 'cancelled';
  attendee_name: string;
  attendee_email: string;
  attendee_timezone: string;
  notes: string;
  cancellation_reason: string | null;
  created_at: string;
}

export interface User {
  id: string;
  email: string;
  name: string;
  timezone: string;
}

export interface EventType {
  id: string;
  owner_id: string;
  slug: string;
  title: string;
  description: string;
  duration_minutes: number;
  location: string;
  minimum_notice_minutes: number;
  buffer_before_minutes: number;
  buffer_after_minutes: number;
  horizon_days: number;
  is_active: boolean;
  created_at: string;
  updated_at: string;
}

export interface EventTypePayload {
  slug: string;
  title: string;
  description: string;
  duration_minutes: number;
  location: string;
  minimum_notice_minutes: number;
  buffer_before_minutes: number;
  buffer_after_minutes: number;
  horizon_days: number;
  is_active: boolean;
}

export interface WeeklyRule {
  weekday: number;
  start: string;
  end: string;
}

export interface Window {
  start: string;
  end: string;
}

export interface Override {
  date: string;
  closed: boolean;
  windows: Window[];
}

export interface Schedule {
  timezone: string;
  weekly: WeeklyRule[];
  overrides: Override[];
}
