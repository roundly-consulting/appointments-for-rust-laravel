//! Wall clock ⇄ instant, the way PHP (timelib) does it, so the PHP twin and this crate store the
//! same instant for the same input, DST gaps and folds included.
//!
//! jiff resolves an ambiguous or missing wall clock one fixed way. timelib does not: a parsed
//! text (`Carbon::parse($text, $zone)`) in a fold takes the standard offset in zones east of
//! UTC and the daylight one west of it, and date arithmetic (`addDays`, `addMonthsNoOverflow`)
//! keeps the daylight flag of the moment it started from. Both move a time in a gap forward.
//! [`resolve`] is timelib's `do_adjust_timezone()` on jiff's zone data; the recurrence and
//! scheduling goldens pin it on New York, Bratislava, Sydney, Lord Howe and Santiago.

use laravel::time::civil::DateTime;
use laravel::time::tz::{Offset, TimeZone};
use laravel::time::{SignedDuration, Timestamp, ZonedDateTime};

/// Two hours, timelib's window for a DST change.
const TWO_HOURS: i64 = 7200;

/// The offset in force at `second`, the transition that started it (`i64::MIN` when none) and
/// whether it is daylight time.
fn info(zone: &TimeZone, second: i64) -> (i64, i64, bool) {
    let Ok(at) = Timestamp::from_second(second) else {
        return (0, i64::MIN, false);
    };
    let offset_info = zone.to_offset_info(at);
    let transition = at
        .checked_add(SignedDuration::from_nanos(1))
        .ok()
        .and_then(|after| zone.preceding(after).next())
        .map_or(i64::MIN, |transition| transition.timestamp().as_second());
    (
        i64::from(offset_info.offset().seconds()),
        transition,
        offset_info.dst().is_dst(),
    )
}

/// The instant of the wall clock `local` in `zone`.
///
/// `source_dst` is `None` for a parsed text, and the daylight flag of the moment the arithmetic
/// started from (timelib's `t->dst` with `have_zone`) otherwise.
pub(crate) fn resolve(local: DateTime, zone: &TimeZone, source_dst: Option<bool>) -> Timestamp {
    let wall = Offset::UTC.to_timestamp(local).unwrap_or(Timestamp::UNIX_EPOCH);
    let sse = wall.as_second();
    let (current_offset, _, current_dst) = info(zone, sse);
    let after = info(zone, sse.saturating_sub(current_offset));
    let mut actual = after;
    if let Some(source_dst) = source_dst
        && current_offset == after.0
    {
        if current_offset >= 0 && source_dst && !current_dst {
            let earlier = info(zone, sse - current_offset - TWO_HOURS);
            if earlier.0 != after.0 && sse - earlier.0 < after.1 {
                actual = earlier;
            }
        } else if current_offset <= 0 && current_dst && !source_dst {
            let later = info(zone, sse - current_offset + TWO_HOURS);
            if later.0 != after.0 && sse - later.0 >= later.1 {
                actual = later;
            }
        }
    }
    let (actual_offset, actual_transition, _) = actual;
    let in_transition = actual_transition != i64::MIN
        && sse - actual_offset >= actual_transition.saturating_add(current_offset - actual_offset)
        && sse - actual_offset < actual_transition;
    let adjust = if current_offset != actual_offset && !in_transition {
        -actual_offset
    } else {
        -current_offset
    };
    let seconds = Timestamp::from_second(sse + adjust).unwrap_or(wall);
    seconds
        .checked_add(SignedDuration::from_nanos(i64::from(local.subsec_nanosecond())))
        .unwrap_or(seconds)
}

/// `local` in `zone`, as a zoned moment, resolved like [`resolve`].
pub(crate) fn zoned(local: DateTime, zone: &TimeZone, source_dst: Option<bool>) -> ZonedDateTime {
    resolve(local, zone, source_dst).to_zoned_datetime(zone.clone())
}

/// Whether `moment` is in daylight time.
pub(crate) fn is_dst(moment: &ZonedDateTime) -> bool {
    moment.time_zone().to_offset_info(moment.timestamp()).dst().is_dst()
}

/// `moment` truncated to the whole second, as the `timestamp` columns store it.
pub(crate) fn whole_second(moment: Timestamp) -> Timestamp {
    Timestamp::from_second(moment.as_second()).unwrap_or(moment)
}

/// Whole minutes from `start` to `end`, truncated toward zero (PHP's `(int) diffInMinutes()`).
pub(crate) fn minutes_between(start: Timestamp, end: Timestamp) -> i64 {
    let nanos = end.as_nanosecond() - start.as_nanosecond();
    i64::try_from(nanos / 60_000_000_000).unwrap_or(if nanos < 0 { i64::MIN } else { i64::MAX })
}

/// `start` plus `minutes`; past the last (or first) instant a timestamp holds, that instant, so
/// the end never collapses onto the start (a zero-length booking overlaps nothing).
pub(crate) fn plus_minutes(start: Timestamp, minutes: i64) -> Timestamp {
    start
        .checked_add(SignedDuration::from_secs(minutes.saturating_mul(60)))
        .unwrap_or(if minutes < 0 { Timestamp::MIN } else { Timestamp::MAX })
}

/// `moment` as ISO 8601 with its offset (Carbon's `toIso8601String()`).
pub(crate) fn iso8601(moment: &ZonedDateTime) -> String {
    moment.strftime("%Y-%m-%dT%H:%M:%S%:z").to_string()
}

/// A zone by IANA name (case-insensitive, as PHP accepts it).
pub(crate) fn zone(name: &str) -> Option<TimeZone> {
    TimeZone::get(name.trim()).ok()
}

/// A text moment in the ISO 8601 forms `Carbon::parse()` reads the same way: `2026-07-01`,
/// `2026-07-01 17:30`, `2026-07-01T17:30:15`, with optional fractional seconds and an optional
/// `Z` or `±hh:mm` / `±hhmm` / `±hh` offset. A text without an offset is a wall clock in `zone`;
/// one with an offset is that instant, shown at that offset.
pub(crate) fn parse(text: &str, zone: &TimeZone) -> Option<ZonedDateTime> {
    let text = text.trim();
    let (date, rest) = text.split_at_checked(10)?;
    let date: laravel::time::civil::Date = date.parse().ok()?;
    let (time, offset) = if rest.is_empty() {
        (laravel::time::civil::Time::midnight(), None)
    } else {
        let rest = rest.strip_prefix(['T', 't', ' '])?;
        let (clock, offset) = split_offset(rest)?;
        (parse_clock(clock)?, offset)
    };
    let local = date.to_datetime(time);
    match offset {
        Some(offset) => {
            let instant = offset.to_timestamp(local).ok()?;
            Some(instant.to_zoned_datetime(TimeZone::fixed(offset)))
        }
        None => Some(zoned(local, zone, None)),
    }
}

/// The clock and the offset of `rest` (`17:30:00+05:00`, `17:30Z`, `17:30`).
fn split_offset(rest: &str) -> Option<(&str, Option<Offset>)> {
    if let Some(clock) = rest.strip_suffix(['Z', 'z']) {
        return Some((clock, Some(Offset::UTC)));
    }
    let Some(at) = rest.rfind(['+', '-']) else {
        return Some((rest, None));
    };
    let (clock, offset) = rest.split_at(at);
    let sign: i32 = if offset.starts_with('-') { -1 } else { 1 };
    let digits: String = offset[1..].chars().filter(|character| *character != ':').collect();
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) || !matches!(digits.len(), 2 | 4) {
        return None;
    }
    let hours: i32 = digits.get(0..2)?.parse().ok()?;
    let minutes: i32 = digits.get(2..4).map_or(Some(0), |minutes| minutes.parse().ok())?;
    if hours > 23 || minutes > 59 || (offset.len() == 6 && offset.as_bytes().get(3) != Some(&b':')) {
        return None;
    }
    let offset = Offset::from_seconds(sign * (hours * 3600 + minutes * 60)).ok()?;
    Some((clock, Some(offset)))
}

/// `HH:MM`, `HH:MM:SS` or `HH:MM:SS.ffffff`.
fn parse_clock(clock: &str) -> Option<laravel::time::civil::Time> {
    let (whole, fraction) = match clock.split_once(['.', ',']) {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (clock, None),
    };
    let parts: Vec<&str> = whole.split(':').collect();
    let number = |part: &str| -> Option<i8> {
        (part.len() == 2 && part.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| part.parse().ok())
            .flatten()
    };
    let (hour, minute, second) = match parts.as_slice() {
        [hour, minute] => (number(hour)?, number(minute)?, 0),
        [hour, minute, second] => (number(hour)?, number(minute)?, number(second)?),
        _ => return None,
    };
    if fraction.is_some() && parts.len() != 3 {
        return None;
    }
    let nanos = match fraction {
        Some(fraction) if !fraction.is_empty() && fraction.bytes().all(|byte| byte.is_ascii_digit()) => {
            let padded: String = fraction.chars().chain(std::iter::repeat('0')).take(9).collect();
            padded.parse::<i32>().ok()?
        }
        Some(_) => return None,
        None => 0,
    };
    laravel::time::civil::Time::new(hour, minute, second, nanos).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str, zone: &str) -> String {
        let zone = TimeZone::get(zone).expect("zone");
        parse(text, &zone).map_or_else(|| "none".to_owned(), |moment| iso8601(&moment))
    }

    #[test]
    fn texts_parse_like_carbon() {
        assert_eq!(at("2026-07-01", "UTC"), "2026-07-01T00:00:00+00:00");
        assert_eq!(at("2026-07-01t17:30", "UTC"), "2026-07-01T17:30:00+00:00");
        assert_eq!(at("2026-07-01 17:30:00.5+0130", "UTC"), "2026-07-01T17:30:00+01:30");
        assert_eq!(at("2026-07-01 17:30-03", "UTC"), "2026-07-01T17:30:00-03:00");
        for junk in [
            "tomorrow",
            "2026-07-01 7:30",
            "2026-07-01 17:30:00.",
            "2026-07-01 17:30.5",
            "2026-07-01 17:30+5",
            "2026-07-01 17:30+0560",
            "2026-07-01 17:30+05-30",
            "2026-07-01 25:00",
            "2026-07-01X17:30",
            "2026-13-01",
            "2026-07-01 17:30:00:00",
            "2026-07",
        ] {
            assert_eq!(at(junk, "UTC"), "none", "{junk}");
        }
    }

    #[test]
    fn the_helpers_hold_at_the_edges() {
        let start = Timestamp::from_second(0).expect("epoch");
        assert_eq!(minutes_between(start, plus_minutes(start, -3)), -3);
        // Past the last instant: that instant, never the start.
        let late = Timestamp::MAX.checked_sub(SignedDuration::from_secs(60)).expect("late");
        assert_eq!(plus_minutes(late, 525_600), Timestamp::MAX);
        assert_eq!(plus_minutes(start, i64::MAX), Timestamp::MAX);
        assert!(zone("Mars/Base").is_none());
    }
}
