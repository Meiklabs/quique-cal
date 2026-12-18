use chrono::{DateTime, Utc};

pub struct IcsEvent<'a> {
    pub uid: &'a str,
    pub sequence: i32,
    pub cancelled: bool,
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
    pub summary: &'a str,
    pub description: &'a str,
    pub location: &'a str,
    pub organizer_name: &'a str,
    pub organizer_email: &'a str,
    pub attendee_name: &'a str,
    pub attendee_email: &'a str,
    pub now: DateTime<Utc>,
}

fn escape_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            other => out.push(other),
        }
    }
    out
}

fn escape_param(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .map(|c| match c {
            '"' => '\'',
            '\r' | '\n' => ' ',
            other => other,
        })
        .collect();
    format!("\"{}\"", cleaned.trim())
}

// RFC 5545: lines are folded at 75 octets without splitting UTF-8 characters.
fn fold_line(line: &str) -> String {
    if line.len() <= 75 {
        return line.to_string();
    }
    let mut parts: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut limit = 75usize;
    for ch in line.chars() {
        if current.len() + ch.len_utf8() > limit {
            parts.push(std::mem::take(&mut current));
            limit = 74;
        }
        current.push(ch);
    }
    parts.push(current);
    parts.join("\r\n ")
}

pub fn generate_ics(event: &IcsEvent) -> String {
    let method = if event.cancelled { "CANCEL" } else { "REQUEST" };
    let status = if event.cancelled {
        "CANCELLED"
    } else {
        "CONFIRMED"
    };
    let lines = vec![
        "BEGIN:VCALENDAR".to_string(),
        "VERSION:2.0".to_string(),
        "PRODID:-//Quique Cal//Calendario//ES".to_string(),
        "CALSCALE:GREGORIAN".to_string(),
        format!("METHOD:{method}"),
        "BEGIN:VEVENT".to_string(),
        format!("UID:{}", event.uid),
        format!("SEQUENCE:{}", event.sequence),
        format!("DTSTAMP:{}", event.now.format("%Y%m%dT%H%M%SZ")),
        format!("DTSTART:{}", event.starts_at.format("%Y%m%dT%H%M%SZ")),
        format!("DTEND:{}", event.ends_at.format("%Y%m%dT%H%M%SZ")),
        format!("SUMMARY:{}", escape_text(event.summary)),
        format!("DESCRIPTION:{}", escape_text(event.description)),
        format!("LOCATION:{}", escape_text(event.location)),
        format!(
            "ORGANIZER;CN={}:mailto:{}",
            escape_param(event.organizer_name),
            event.organizer_email
        ),
        format!(
            "ATTENDEE;CN={};ROLE=REQ-PARTICIPANT;PARTSTAT=ACCEPTED;RSVP=FALSE:mailto:{}",
            escape_param(event.attendee_name),
            event.attendee_email
        ),
        format!("STATUS:{status}"),
        "END:VEVENT".to_string(),
        "END:VCALENDAR".to_string(),
    ];
    let mut out = lines
        .iter()
        .map(|line| fold_line(line))
        .collect::<Vec<_>>()
        .join("\r\n");
    out.push_str("\r\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn sample<'a>(summary: &'a str, cancelled: bool) -> IcsEvent<'a> {
        IcsEvent {
            uid: "booking-123@quique-cal",
            sequence: 1,
            cancelled,
            starts_at: Utc.with_ymd_and_hms(2026, 12, 21, 9, 0, 0).unwrap(),
            ends_at: Utc.with_ymd_and_hms(2026, 12, 21, 10, 0, 0).unwrap(),
            summary,
            description: "Línea uno\nLínea dos; con coma, y barra \\",
            location: "Sala 2",
            organizer_name: "Ana",
            organizer_email: "ana@example.com",
            attendee_name: "Luis",
            attendee_email: "luis@example.com",
            now: Utc.with_ymd_and_hms(2026, 12, 1, 12, 0, 0).unwrap(),
        }
    }

    #[test]
    fn generates_request_with_escaped_fields_and_crlf() {
        let ics = generate_ics(&sample("Reserva; prueba, con acentos", false));
        assert!(ics.contains("METHOD:REQUEST\r\n"));
        assert!(ics.contains("STATUS:CONFIRMED\r\n"));
        assert!(ics.contains("DTSTART:20261221T090000Z\r\n"));
        assert!(ics.contains("DTEND:20261221T100000Z\r\n"));
        assert!(ics.contains("SUMMARY:Reserva\\; prueba\\, con acentos\r\n"));
        assert!(ics.contains("DESCRIPTION:Línea uno\\nLínea dos\\; con coma\\, y barra \\\\\r\n"));
        let unfolded = ics.replace("\r\n ", "");
        assert!(ics.contains("ORGANIZER;CN=\"Ana\":mailto:ana@example.com\r\n"));
        assert!(unfolded.contains("ATTENDEE;CN=\"Luis\";ROLE=REQ-PARTICIPANT;PARTSTAT=ACCEPTED;RSVP=FALSE:mailto:luis@example.com\r\n"));
        assert!(ics.ends_with("END:VCALENDAR\r\n"));
    }

    #[test]
    fn cancellation_uses_cancel_method() {
        let ics = generate_ics(&sample("Reserva", true));
        assert!(ics.contains("METHOD:CANCEL\r\n"));
        assert!(ics.contains("STATUS:CANCELLED\r\n"));
    }

    #[test]
    fn long_utf8_lines_are_folded_within_75_octets() {
        let long = "ñ".repeat(80);
        let ics = generate_ics(&sample(&long, false));
        for line in ics.split("\r\n") {
            assert!(line.len() <= 75, "line too long: {} octets", line.len());
        }
        let unfolded = ics.replace("\r\n ", "");
        assert!(unfolded.contains(&format!("SUMMARY:{long}\r\n")));
    }
}
