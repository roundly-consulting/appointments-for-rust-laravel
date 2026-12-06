use contacts_for_rust_laravel::{ContactBook, ContactsError};
use geolocation_for_rust_laravel::HasLocation;
use laravel::time::Timestamp;

use crate::enums::Status;
use crate::error::Result;
use crate::models::Appointment;
use crate::support::hosts::{Presence, registry};
use crate::support::php::number_format;

const CRLF: &str = "\r\n";
const PRODID: &str = "-//Roundly Consulting//Appointments for Laravel//EN";

/// Appointments as one RFC 5545 calendar, a `VEVENT` each (the PHP `IcsGenerator`), byte for
/// byte as the PHP twin writes it.
///
/// The `UID` is the appointment's stored UUID at the `APP_URL` host. `ORGANIZER` is the
/// appointment's primary email contact; each participant with a primary email contact is an
/// `ATTENDEE`, named by [`HasAppointments::appointment_display_name`](crate::HasAppointments)
/// when its model is registered. Lines longer than 75 octets fold on character boundaries.
#[derive(Debug, Clone, Copy, Default)]
pub struct RenderIcs;

impl RenderIcs {
    /// The action.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// The calendar.
    ///
    /// # Errors
    ///
    /// A database error (reading contacts and participants).
    pub async fn execute(&self, appointments: &[Appointment]) -> Result<String> {
        let mut lines = vec![
            "BEGIN:VCALENDAR".to_owned(),
            "VERSION:2.0".to_owned(),
            format!("PRODID:{PRODID}"),
            "CALSCALE:GREGORIAN".to_owned(),
        ];
        let host = uid_host();
        for appointment in appointments {
            lines.extend(event(appointment, &host).await?);
        }
        lines.push("END:VCALENDAR".to_owned());
        let folded: Vec<String> = lines.iter().map(|line| fold(line)).collect();
        Ok(folded.join(CRLF) + CRLF)
    }
}

async fn event(appointment: &Appointment, host: &str) -> Result<Vec<String>> {
    let start = appointment.starts_at;
    let end = appointment.end();
    let mut lines = vec![
        "BEGIN:VEVENT".to_owned(),
        format!("UID:{}@{host}", appointment.uuid),
        format!("DTSTAMP:{}", stamp(laravel::now().timestamp())),
        format!("DTSTART:{}", stamp(start)),
        format!("DTEND:{}", stamp(end)),
        format!("SUMMARY:{}", escape(&appointment.name)),
        format!("STATUS:{}", status(appointment.status)),
    ];
    if let Some(description) = appointment.description.as_deref().filter(|text| !text.is_empty()) {
        lines.push(format!("DESCRIPTION:{}", escape(description)));
    }
    if let Some(location) = location(appointment) {
        lines.push(format!("LOCATION:{}", escape(&location)));
    }
    if let Some(coordinates) = appointment.coordinates().ok().flatten() {
        lines.push(format!(
            "GEO:{};{}",
            coordinate(coordinates.latitude()),
            coordinate(coordinates.longitude())
        ));
    }
    if let Some(organizer) = ContactBook::new(appointment.model_ref()).primary("email").await? {
        // Contacts stores a missing name as '' (a NOT NULL column), so the label stands in.
        let name = if organizer.name.is_empty() {
            organizer.label.clone()
        } else {
            Some(organizer.name.clone())
        };
        if let Some(email) = organizer.value.as_deref() {
            lines.push(calendar_user("ORGANIZER", name.as_deref(), email));
        }
    }
    let models = registry().await;
    for row in appointment.participants().get().await? {
        let participant = row.participant();
        let Presence::Present(name) = models.display(&participant).await? else {
            continue;
        };
        // A participant whose key the contacts table can't hold (a UUID participant beside an
        // integer-keyed contacts build) carries no contacts, as PHP skips a model without them.
        let email = match ContactBook::new(participant).primary("email").await {
            Err(ContactsError::UnsupportedKey(_)) => None,
            other => other?,
        };
        if let Some(email) = email
            .and_then(|contact| contact.value)
            .filter(|email| !email.is_empty())
        {
            lines.push(calendar_user("ATTENDEE", name.as_deref(), &email));
        }
    }
    lines.push("END:VEVENT".to_owned());
    Ok(lines)
}

/// The host of `APP_URL` (PHP's `parse_url($url, PHP_URL_HOST)`), else the package name.
fn uid_host() -> String {
    let url = laravel::context::Context::current().map_or_else(String::new, |_| laravel::config().app.url.clone());
    host_of(&url).unwrap_or_else(|| "appointments-for-laravel".to_owned())
}

fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("//")?.1;
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let host = if authority.starts_with('[') {
        authority.split_inclusive(']').next()?
    } else {
        authority.split(':').next()?
    };
    (!host.is_empty()).then(|| host.to_owned())
}

fn stamp(moment: Timestamp) -> String {
    moment.strftime("%Y%m%dT%H%M%SZ").to_string()
}

const fn status(status: Status) -> &'static str {
    match status {
        Status::Confirmed | Status::Completed => "CONFIRMED",
        Status::Cancelled | Status::Declined | Status::NoShow => "CANCELLED",
        Status::Pending => "TENTATIVE",
    }
}

fn location(appointment: &Appointment) -> Option<String> {
    if let Some(location) = appointment.location.as_deref().filter(|location| !location.is_empty()) {
        return Some(location.to_owned());
    }
    appointment
        .meta
        .as_ref()?
        .get("location")?
        .as_str()
        .map(ToOwned::to_owned)
}

fn coordinate(value: f64) -> String {
    let text = number_format(value, 6);
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// An `ORGANIZER` / `ATTENDEE` line with an optional `CN` and a `mailto:` value.
fn calendar_user(property: &str, name: Option<&str>, email: &str) -> String {
    let params = match name.filter(|name| !name.is_empty()) {
        Some(name) => format!(";CN={}", param(name, true)),
        None => String::new(),
    };
    format!("{property}{params}:mailto:{}", param(email, false))
}

/// A parameter value: no `"` and no control character (§3.1), quoted when it holds `:`, `;`
/// or `,`.
fn param(value: &str, quote: bool) -> String {
    let clean: String = without_controls(value)
        .chars()
        .filter(|character| *character != '"')
        .collect();
    if quote && clean.contains([':', ';', ',']) {
        format!("\"{clean}\"")
    } else {
        clean
    }
}

/// A TEXT value (§3.3.11): every line break becomes one `\n`, other control characters except a
/// tab are dropped, and `\`, `,`, `;` are escaped.
fn escape(value: &str) -> String {
    let normalised = value.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(normalised.len());
    for character in normalised.chars() {
        match character {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            ',' => out.push_str("\\,"),
            ';' => out.push_str("\\;"),
            '\u{0}'..='\u{8}' | '\u{b}'..='\u{1f}' | '\u{7f}' => {}
            other => out.push(other),
        }
    }
    out
}

/// Every control character except a tab dropped.
fn without_controls(value: &str) -> String {
    value
        .chars()
        .filter(|character| !matches!(character, '\u{0}'..='\u{8}' | '\u{a}'..='\u{1f}' | '\u{7f}'))
        .collect()
}

/// Folds a line longer than 75 octets (§3.1): the first line holds 75 octets, each continuation
/// a space and 74, never splitting a character.
fn fold(line: &str) -> String {
    if line.len() <= 75 {
        return line.to_owned();
    }
    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut limit = 75;
    for character in line.chars() {
        if current.len() + character.len_utf8() > limit {
            chunks.push(std::mem::take(&mut current));
            limit = 74;
        }
        current.push(character);
    }
    chunks.push(current);
    chunks.join("\r\n ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_reads_like_parse_url() {
        assert_eq!(
            host_of("https://bookings.example.test/app").as_deref(),
            Some("bookings.example.test")
        );
        assert_eq!(
            host_of("http://user:pw@example.com:8080?x").as_deref(),
            Some("example.com")
        );
        assert_eq!(host_of("http://[::1]:80/").as_deref(), Some("[::1]"));
        assert_eq!(host_of("example.com"), None);
        assert_eq!(host_of("https:///path"), None);
    }

    #[test]
    fn values_are_escaped_and_quoted() {
        assert_eq!(escape("a\r\nb\rc\\d"), "a\\nb\\nc\\\\d");
        assert_eq!(param("a\"b", true), "ab");
        assert_eq!(param("a;b", true), "\"a;b\"");
        assert_eq!(param("a;b", false), "a;b");
    }
}
