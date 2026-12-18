use std::collections::HashSet;

use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
use serde::Serialize;
use sqlx::FromRow;

pub const MAX_RANGE_DAYS: i64 = 62;

#[derive(Debug, Clone)]
pub struct EventTypeRules {
    pub duration_minutes: i32,
    pub buffer_before_minutes: i32,
    pub buffer_after_minutes: i32,
    pub minimum_notice_minutes: i32,
    pub horizon_days: i32,
}

#[derive(Debug, Clone)]
pub struct WeeklyRule {
    pub weekday: i16,
    pub start: NaiveTime,
    pub end: NaiveTime,
}

#[derive(Debug, Clone)]
pub struct OverrideWindow {
    pub date: NaiveDate,
    pub start: NaiveTime,
    pub end: NaiveTime,
}

#[derive(Debug, Clone, FromRow)]
pub struct BusyRange {
    pub range_start: DateTime<Utc>,
    pub range_end: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Slot {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

pub struct SlotParams<'a> {
    pub rules: &'a EventTypeRules,
    pub host_tz: Tz,
    pub weekly: &'a [WeeklyRule],
    pub overrides: &'a [OverrideWindow],
    pub blocked_dates: &'a HashSet<NaiveDate>,
    pub busy: &'a [BusyRange],
    pub now: DateTime<Utc>,
    pub from: NaiveDate,
    pub to: NaiveDate,
}

pub fn local_to_utc(tz: Tz, local: NaiveDateTime) -> Option<DateTime<Utc>> {
    tz.from_local_datetime(&local)
        .earliest()
        .map(|dt| dt.with_timezone(&Utc))
}

pub fn compute_slots(params: &SlotParams) -> Vec<Slot> {
    let rules = params.rules;
    let duration = Duration::minutes(rules.duration_minutes as i64);
    let earliest = params.now + Duration::minutes(rules.minimum_notice_minutes as i64);
    let latest = params.now + Duration::days(rules.horizon_days as i64);

    let mut slots = Vec::new();
    let mut seen = HashSet::new();
    let mut date = params.from;
    while date <= params.to {
        if !params.blocked_dates.contains(&date) {
            let weekday = date.weekday().number_from_monday() as i16;
            let mut windows: Vec<(NaiveTime, NaiveTime)> = params
                .overrides
                .iter()
                .filter(|o| o.date == date)
                .map(|o| (o.start, o.end))
                .collect();
            if windows.is_empty() {
                windows = params
                    .weekly
                    .iter()
                    .filter(|w| w.weekday == weekday)
                    .map(|w| (w.start, w.end))
                    .collect();
            }
            windows.sort_by_key(|(start, _)| *start);
            for (window_start, window_end) in windows {
                let Some(window_start_utc) =
                    local_to_utc(params.host_tz, date.and_time(window_start))
                else {
                    continue;
                };
                let Some(window_end_utc) = local_to_utc(params.host_tz, date.and_time(window_end))
                else {
                    continue;
                };
                let day_end = date.and_time(window_end);
                let mut cursor = date.and_time(window_start);
                while cursor + duration <= day_end {
                    if let Some(start_utc) = local_to_utc(params.host_tz, cursor) {
                        let end_utc = start_utc + duration;
                        let inside_window =
                            start_utc >= window_start_utc && end_utc <= window_end_utc;
                        let inside_notice = start_utc >= earliest && start_utc <= latest;
                        let extended_start =
                            start_utc - Duration::minutes(rules.buffer_before_minutes as i64);
                        let extended_end =
                            end_utc + Duration::minutes(rules.buffer_after_minutes as i64);
                        let clashes = params
                            .busy
                            .iter()
                            .any(|b| b.range_start < extended_end && extended_start < b.range_end);
                        if inside_window && inside_notice && !clashes && seen.insert(start_utc) {
                            slots.push(Slot {
                                start: start_utc,
                                end: end_utc,
                            });
                        }
                    }
                    cursor += duration;
                }
            }
        }
        match date.succ_opt() {
            Some(next) => date = next,
            None => break,
        }
    }
    slots.sort_by_key(|s| s.start);
    slots
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{NaiveDate, TimeZone};
    use chrono_tz::America::New_York;

    fn rules(duration_minutes: i32) -> EventTypeRules {
        EventTypeRules {
            duration_minutes,
            buffer_before_minutes: 0,
            buffer_after_minutes: 0,
            minimum_notice_minutes: 0,
            horizon_days: 60,
        }
    }

    fn rule(weekday: i16, start: &str, end: &str) -> WeeklyRule {
        WeeklyRule {
            weekday,
            start: chrono::NaiveTime::parse_from_str(start, "%H:%M").unwrap(),
            end: chrono::NaiveTime::parse_from_str(end, "%H:%M").unwrap(),
        }
    }

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn utc(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, m, d, h, min, 0).unwrap()
    }

    fn compute(
        rules: &EventTypeRules,
        tz: Tz,
        weekly: &[WeeklyRule],
        busy: &[BusyRange],
        now: DateTime<Utc>,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Vec<DateTime<Utc>> {
        let params = SlotParams {
            rules,
            host_tz: tz,
            weekly,
            overrides: &[],
            blocked_dates: &HashSet::new(),
            busy,
            now,
            from,
            to,
        };
        compute_slots(&params)
            .into_iter()
            .map(|s| s.start)
            .collect()
    }

    #[test]
    fn offers_slots_at_duration_steps_inside_window() {
        let r = rules(60);
        let weekly = [rule(1, "09:00", "11:30")];
        let got = compute(
            &r,
            chrono_tz::UTC,
            &weekly,
            &[],
            utc(2026, 12, 1, 0, 0),
            date(2026, 12, 21),
            date(2026, 12, 21),
        );
        assert_eq!(got, vec![utc(2026, 12, 21, 9, 0), utc(2026, 12, 21, 10, 0)]);
    }

    #[test]
    fn respects_busy_ranges_and_buffers() {
        let mut r = rules(30);
        r.buffer_before_minutes = 15;
        let weekly = [rule(1, "09:00", "12:00")];
        let busy = [BusyRange {
            range_start: utc(2026, 12, 21, 10, 0),
            range_end: utc(2026, 12, 21, 10, 30),
        }];
        let got = compute(
            &r,
            chrono_tz::UTC,
            &weekly,
            &busy,
            utc(2026, 12, 1, 0, 0),
            date(2026, 12, 21),
            date(2026, 12, 21),
        );
        // 10:00 and 10:30 touch the busy range once the 15-minute buffer is added; 09:30 ends exactly at 10:00.
        assert_eq!(
            got,
            vec![
                utc(2026, 12, 21, 9, 0),
                utc(2026, 12, 21, 9, 30),
                utc(2026, 12, 21, 11, 0),
                utc(2026, 12, 21, 11, 30),
            ]
        );
    }

    #[test]
    fn respects_minimum_notice_and_horizon() {
        let mut r = rules(60);
        r.minimum_notice_minutes = 45;
        r.horizon_days = 8;
        let weekly = [rule(1, "09:00", "12:00")];
        let now = utc(2026, 12, 21, 8, 30);
        let got = compute(
            &r,
            chrono_tz::UTC,
            &weekly,
            &[],
            now,
            date(2026, 12, 21),
            date(2026, 12, 30),
        );
        assert_eq!(
            got,
            vec![
                utc(2026, 12, 21, 10, 0),
                utc(2026, 12, 21, 11, 0),
                utc(2026, 12, 28, 9, 0),
                utc(2026, 12, 28, 10, 0),
                utc(2026, 12, 28, 11, 0),
            ]
        );
    }

    #[test]
    fn spring_forward_skips_nonexistent_local_times() {
        let r = rules(30);
        let weekly = [rule(7, "01:00", "05:00")];
        let got = compute(
            &r,
            New_York,
            &weekly,
            &[],
            utc(2026, 3, 1, 0, 0),
            date(2026, 3, 8),
            date(2026, 3, 8),
        );
        assert_eq!(
            got,
            vec![
                utc(2026, 3, 8, 6, 0),
                utc(2026, 3, 8, 6, 30),
                utc(2026, 3, 8, 7, 0),
                utc(2026, 3, 8, 7, 30),
                utc(2026, 3, 8, 8, 0),
                utc(2026, 3, 8, 8, 30),
            ]
        );
    }

    #[test]
    fn fall_back_keeps_both_sides_of_transition_consistent() {
        let r = rules(60);
        let weekly = [rule(7, "00:00", "04:00")];
        let got = compute(
            &r,
            New_York,
            &weekly,
            &[],
            utc(2026, 11, 1, 0, 0),
            date(2026, 11, 1),
            date(2026, 11, 1),
        );
        assert_eq!(
            got,
            vec![
                utc(2026, 11, 1, 4, 0),
                utc(2026, 11, 1, 5, 0),
                utc(2026, 11, 1, 7, 0),
                utc(2026, 11, 1, 8, 0),
            ]
        );
    }

    #[test]
    fn overrides_replace_weekly_and_blocked_dates_remove_everything() {
        let r = rules(60);
        let weekly = [rule(1, "09:00", "11:00")];
        let overrides = vec![OverrideWindow {
            date: date(2026, 12, 21),
            start: chrono::NaiveTime::from_hms_opt(14, 0, 0).unwrap(),
            end: chrono::NaiveTime::from_hms_opt(15, 0, 0).unwrap(),
        }];
        let mut blocked = HashSet::new();
        blocked.insert(date(2026, 12, 28));
        let mut params = SlotParams {
            rules: &r,
            host_tz: chrono_tz::UTC,
            weekly: &weekly,
            overrides: &overrides,
            blocked_dates: &blocked,
            busy: &[],
            now: utc(2026, 12, 1, 0, 0),
            from: date(2026, 12, 21),
            to: date(2026, 12, 28),
        };
        let got: Vec<_> = compute_slots(&params)
            .into_iter()
            .map(|s| s.start)
            .collect();
        assert_eq!(got, vec![utc(2026, 12, 21, 14, 0)]);

        params.overrides = &[];
        let got: Vec<_> = compute_slots(&params)
            .into_iter()
            .map(|s| s.start)
            .collect();
        assert_eq!(got, vec![utc(2026, 12, 21, 9, 0), utc(2026, 12, 21, 10, 0)]);
    }
}
