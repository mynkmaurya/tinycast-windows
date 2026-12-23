use serde::{Deserialize, Serialize};
use windows::ApplicationModel::Appointments::AppointmentManager;
use windows::Foundation::DateTime as WinRtDateTime;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeetingEvent {
    pub title: String,
    pub start_text: String,
    pub location: String,
    pub meeting_url: Option<String>,
}

/// Extracts Zoom / Teams / Google Meet / Webex links from calendar notes or locations.
pub fn extract_meeting_url(text: &str) -> Option<String> {
    for token in text.split_whitespace() {
        let cleaned = token.trim_matches(|c: char| matches!(c, '<' | '>' | '"' | '\'' | ',' | ')'));
        let low = cleaned.to_ascii_lowercase();
        if low.starts_with("https://")
            && (low.contains("zoom.us/")
                || low.contains("meet.google.com/")
                || low.contains("teams.microsoft.com/")
                || low.contains("webex.com/"))
        {
            return Some(cleaned.to_string());
        }
    }
    None
}

/// Parses `.ics` calendar feeds (useful when Outlook/Google Calendar exports ICS locally).
pub fn parse_ics_events(ics_text: &str) -> Vec<MeetingEvent> {
    let mut events = Vec::new();
    let mut in_event = false;
    let mut title = String::new();
    let mut start = String::new();
    let mut location = String::new();
    let mut desc = String::new();

    for line in ics_text.lines() {
        let trimmed = line.trim();
        if trimmed == "BEGIN:VEVENT" {
            in_event = true;
            title.clear();
            start.clear();
            location.clear();
            desc.clear();
            continue;
        }
        if trimmed == "END:VEVENT" {
            if in_event && !title.is_empty() {
                let meeting_url = extract_meeting_url(&location).or_else(|| extract_meeting_url(&desc));
                events.push(MeetingEvent {
                    title: title.clone(),
                    start_text: start.clone(),
                    location: location.clone(),
                    meeting_url,
                });
            }
            in_event = false;
            continue;
        }
        if !in_event {
            continue;
        }
        if let Some((key, val)) = trimmed.split_once(':') {
            let key_base = key.split(';').next().unwrap_or(key);
            match key_base {
                "SUMMARY" => title = val.to_string(),
                "DTSTART" => start = val.to_string(),
                "LOCATION" => location = val.to_string(),
                "DESCRIPTION" => desc = val.replace("\\n", " "),
                _ => {}
            }
        }
    }
    events
}

/// Queries Windows WinRT `AppointmentManager` for upcoming calendar items over the next `hours`.
pub fn query_windows_appointments(hours: i64) -> Vec<MeetingEvent> {
    let Ok(store_op) = AppointmentManager::RequestStoreAsync(
        windows::ApplicationModel::Appointments::AppointmentStoreAccessType::AllCalendarsReadOnly,
    ) else {
        return Vec::new();
    };
    let Ok(store) = store_op.get() else {
        return Vec::new();
    };
    // FILETIME epoch 1601-01-01 -> Unix epoch 1970-01-01 delta in 100ns ticks
    const UNIX_TO_FILETIME_TICKS: i64 = 116_444_736_000_000_000;
    let now_unix = chrono::Utc::now().timestamp();
    let start_ticks = now_unix * 10_000_000 + UNIX_TO_FILETIME_TICKS;
    let span = windows::Foundation::TimeSpan {
        Duration: hours * 3600 * 10_000_000,
    };
    let Ok(find_op) = store.FindAppointmentsAsync(WinRtDateTime { UniversalTime: start_ticks }, span) else {
        return Vec::new();
    };
    let Ok(list) = find_op.get() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for appt in list {
        let title = appt.Subject().map(|s| s.to_string()).unwrap_or_default();
        let location = appt.Location().map(|s| s.to_string()).unwrap_or_default();
        let details = appt.Details().map(|s| s.to_string()).unwrap_or_default();
        let meeting_url = extract_meeting_url(&location).or_else(|| extract_meeting_url(&details));
        out.push(MeetingEvent {
            title,
            start_text: "Upcoming".to_string(),
            location,
            meeting_url,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ics_and_extracts_meeting_links() {
        let ics = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nSUMMARY:Design Sync\nDTSTART:20261224T100000Z\nLOCATION:https://meet.google.com/abc-defg-hij\nEND:VEVENT\nEND:VCALENDAR";
        let events = parse_ics_events(ics);
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].meeting_url.as_deref(),
            Some("https://meet.google.com/abc-defg-hij")
        );
    }
}
