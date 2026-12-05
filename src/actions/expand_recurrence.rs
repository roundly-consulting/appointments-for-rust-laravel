use laravel::time::civil::DateTime;
use laravel::time::{Span, ZonedDateTime};

use crate::config::AppointmentsConfig;
use crate::data::RecurrenceRule;
use crate::enums::Frequency;
use crate::error::Result;
use crate::support::time::{is_dst, zoned};

/// The start times a recurrence rule expands to (the PHP `RecurrenceExpander`), in the start's
/// own zone, so a daily 09:00 stays 09:00 local across a daylight-saving change. Nothing is
/// written.
///
/// Without weekdays, the first occurrence is the start and each next one is `interval` days,
/// weeks or months on, always counted from the start (a month-end clamp doesn't compound). With
/// weekdays, every listed weekday of each active day, week (Monday-based, counted from the
/// start's week) or month occurs, from the start on. A wall clock in a DST gap moves forward; one
/// in a fold keeps the start's daylight flag, as PHP's date arithmetic does.
#[derive(Debug, Clone)]
pub struct ExpandRecurrence {
    config: AppointmentsConfig,
}

impl Default for ExpandRecurrence {
    fn default() -> Self {
        Self::new()
    }
}

impl ExpandRecurrence {
    /// The action, with the settings in force.
    #[must_use]
    pub fn new() -> Self {
        Self::with_config(AppointmentsConfig::current())
    }

    /// The action, with `config`.
    #[must_use]
    pub fn with_config(config: AppointmentsConfig) -> Self {
        Self { config }
    }

    /// The occurrences of `rule` from `start`.
    ///
    /// # Errors
    ///
    /// An invalid rule (`InvalidInterval`, `InvalidCount`, `InvalidWeekday`), or an invalid
    /// `APPOINTMENTS_RECURRENCE_MAX_OCCURRENCES`.
    pub fn execute(&self, start: &ZonedDateTime, rule: &RecurrenceRule) -> Result<Vec<ZonedDateTime>> {
        rule.validate()?;
        let max = self.config.max_occurrences()?;
        let cap = usize::try_from(rule.count.map_or(max, |count| count.min(max))).unwrap_or(0);
        Ok(if rule.by_weekday.is_empty() {
            by_interval(start, rule, cap)
        } else {
            by_weekday(start, rule, cap)
        })
    }
}

/// The wall clock `days` days after `start`'s, resolved with `start`'s daylight flag.
fn plus_days(start: &ZonedDateTime, days: i64) -> Option<ZonedDateTime> {
    let local: DateTime = start.datetime().checked_add(Span::new().try_days(days).ok()?).ok()?;
    Some(zoned(local, start.time_zone(), Some(is_dst(start))))
}

fn by_interval(start: &ZonedDateTime, rule: &RecurrenceRule, cap: usize) -> Vec<ZonedDateTime> {
    let mut occurrences = Vec::new();
    let mut step: i64 = 0;
    while occurrences.len() < cap {
        let offset = step.saturating_mul(rule.interval);
        let cursor = match rule.frequency {
            Frequency::Daily => plus_days(start, offset),
            Frequency::Weekly => plus_days(start, offset.saturating_mul(7)),
            // `try_*`: a huge interval is past every calendar, which ends the series, not a panic.
            Frequency::Monthly => Span::new()
                .try_months(offset)
                .ok()
                .and_then(|span| start.date().checked_add(span).ok())
                .map(|date| zoned(date.to_datetime(start.time()), start.time_zone(), Some(is_dst(start)))),
        };
        let Some(cursor) = cursor else {
            break;
        };
        if is_past_until(&cursor, rule) {
            break;
        }
        occurrences.push(cursor);
        step += 1;
    }
    occurrences
}

fn by_weekday(start: &ZonedDateTime, rule: &RecurrenceRule, cap: usize) -> Vec<ZonedDateTime> {
    let mut occurrences = Vec::new();
    // A rule that can never meet an active period would walk forever; bound it by the longest
    // gap a valid rule can have.
    let width = if rule.frequency == Frequency::Monthly { 31 } else { 7 };
    let cap_steps = i64::try_from(cap).unwrap_or(i64::MAX).saturating_add(1);
    let max_steps = cap_steps.saturating_mul(rule.interval).saturating_mul(width);
    let start_weekday = i64::from(start.weekday().to_monday_one_offset());
    let mut step: i64 = 0;
    while occurrences.len() < cap && step <= max_steps {
        let Some(cursor) = plus_days(start, step) else {
            break;
        };
        if is_past_until(&cursor, rule) {
            break;
        }
        let period = match rule.frequency {
            Frequency::Daily => step,
            Frequency::Weekly => (step + start_weekday - 1).div_euclid(7),
            Frequency::Monthly => {
                (i64::from(cursor.year()) - i64::from(start.year())) * 12 + i64::from(cursor.month())
                    - i64::from(start.month())
            }
        };
        let weekday = i64::from(cursor.weekday().to_monday_one_offset());
        if period % rule.interval == 0 && rule.by_weekday.contains(&weekday) {
            occurrences.push(cursor);
        }
        step += 1;
    }
    occurrences
}

/// An `until` at midnight is a date (RFC 5545's date-only `UNTIL`): the whole day counts,
/// compared as calendar dates. Any other `until` is the last instant an occurrence may start.
fn is_past_until(cursor: &ZonedDateTime, rule: &RecurrenceRule) -> bool {
    let Some(until) = &rule.until else {
        return false;
    };
    if until.time() == laravel::time::civil::Time::midnight() {
        return cursor.date() > until.date();
    }
    cursor.timestamp() > until.timestamp()
}
