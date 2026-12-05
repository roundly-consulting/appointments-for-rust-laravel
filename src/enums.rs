//! The package's closed sets, with the PHP twin's values.

use enums_for_rust_laravel::Helpers;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

/// Where an appointment is in its lifecycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize, Enum, Helpers)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Booked, not confirmed yet (the default).
    #[default]
    Pending,
    /// Confirmed.
    Confirmed,
    /// Cancelled (final).
    Cancelled,
    /// It took place (final).
    Completed,
    /// Declined (final).
    Declined,
    /// Nobody came (final).
    NoShow,
}

impl Status {
    /// Every status, in the PHP twin's order.
    pub const ALL: [Self; 6] = [
        Self::Pending,
        Self::Confirmed,
        Self::Cancelled,
        Self::Completed,
        Self::Declined,
        Self::NoShow,
    ];

    /// The stored value (`pending`, …, `no_show`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Confirmed => "confirmed",
            Self::Cancelled => "cancelled",
            Self::Completed => "completed",
            Self::Declined => "declined",
            Self::NoShow => "no_show",
        }
    }

    /// The UI colour: amber, blue, gray, green, red or orange.
    #[must_use]
    pub const fn color(self) -> &'static str {
        match self {
            Self::Pending => "amber",
            Self::Confirmed => "blue",
            Self::Cancelled => "gray",
            Self::Completed => "green",
            Self::Declined => "red",
            Self::NoShow => "orange",
        }
    }

    /// The statuses it may move to.
    #[must_use]
    pub const fn transitions(self) -> &'static [Self] {
        match self {
            Self::Pending => &[Self::Confirmed, Self::Declined, Self::Cancelled],
            Self::Confirmed => &[Self::Completed, Self::Cancelled, Self::NoShow],
            Self::Cancelled | Self::Completed | Self::Declined | Self::NoShow => &[],
        }
    }

    /// Whether it may move to `to`.
    #[must_use]
    pub fn can_transition_to(self, to: Self) -> bool {
        self.transitions().contains(&to)
    }

    /// Whether it is final: no transition leaves it.
    #[must_use]
    pub const fn is_final(self) -> bool {
        self.transitions().is_empty()
    }
}

impl std::fmt::Display for Status {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The part a participant plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize, Enum, Helpers)]
#[serde(rename_all = "snake_case")]
pub enum ParticipantRole {
    /// Runs the appointment.
    Organiser,
    /// Attends it (the default).
    #[default]
    Attendee,
    /// May attend.
    Optional,
}

impl ParticipantRole {
    /// The stored value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Organiser => "organiser",
            Self::Attendee => "attendee",
            Self::Optional => "optional",
        }
    }
}

/// How often a recurrence repeats.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum, Helpers)]
#[serde(rename_all = "snake_case")]
pub enum Frequency {
    /// Every day.
    Daily,
    /// Every week.
    Weekly,
    /// Every month.
    Monthly,
}

impl Frequency {
    /// The value (`daily`, `weekly`, `monthly`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Daily => "daily",
            Self::Weekly => "weekly",
            Self::Monthly => "monthly",
        }
    }
}
