use chrono::{NaiveDate, NaiveTime};
use chrono_tz::Tz;

use crate::error::AppError;

pub fn parse_time(value: &str) -> Result<NaiveTime, AppError> {
    NaiveTime::parse_from_str(value.trim(), "%H:%M")
        .or_else(|_| NaiveTime::parse_from_str(value.trim(), "%H:%M:%S"))
        .map_err(|_| AppError::BadRequest(format!("Hora inválida '{value}', usa HH:MM.")))
}

pub fn fmt_time(time: NaiveTime) -> String {
    time.format("%H:%M").to_string()
}

pub fn parse_date(value: &str) -> Result<NaiveDate, AppError> {
    NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d")
        .map_err(|_| AppError::BadRequest(format!("Fecha inválida '{value}', usa YYYY-MM-DD.")))
}

pub fn parse_tz(value: &str) -> Result<Tz, AppError> {
    let value = value.trim();
    if let Ok(tz) = value.parse::<Tz>() {
        return Ok(tz);
    }
    let lower = value.to_ascii_lowercase();
    chrono_tz::TZ_VARIANTS
        .iter()
        .copied()
        .find(|tz| tz.name().to_ascii_lowercase() == lower)
        .ok_or_else(|| AppError::BadRequest(format!("Zona horaria IANA desconocida: '{value}'.")))
}

pub fn sort_and_check_overlaps(
    windows: &mut [(NaiveTime, NaiveTime)],
    message: &str,
) -> Result<(), AppError> {
    windows.sort_by_key(|(start, _)| *start);
    for pair in windows.windows(2) {
        if pair[0].1 > pair[1].0 {
            return Err(AppError::BadRequest(message.to_string()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_times_and_timezones() {
        assert_eq!(fmt_time(parse_time("09:30").unwrap()), "09:30");
        assert_eq!(fmt_time(parse_time("09:30:00").unwrap()), "09:30");
        assert!(parse_time("25:00").is_err());
        assert!(parse_tz("America/Madrid").is_err());
        assert_eq!(parse_tz("europe/madrid").unwrap().name(), "Europe/Madrid");
    }

    #[test]
    fn rejects_overlapping_windows() {
        let mut windows = vec![
            (parse_time("14:00").unwrap(), parse_time("16:00").unwrap()),
            (parse_time("09:00").unwrap(), parse_time("15:00").unwrap()),
        ];
        assert!(sort_and_check_overlaps(&mut windows, "solapadas").is_err());
        let mut adjacent = vec![
            (parse_time("09:00").unwrap(), parse_time("12:00").unwrap()),
            (parse_time("12:00").unwrap(), parse_time("14:00").unwrap()),
        ];
        assert!(sort_and_check_overlaps(&mut adjacent, "solapadas").is_ok());
    }
}
