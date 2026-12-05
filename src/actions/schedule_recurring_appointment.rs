use crate::actions::{CreateAppointment, ExpandRecurrence};
use crate::config::AppointmentsConfig;
use crate::data::{AppointmentData, RecurrenceRule};
use crate::error::{AppointmentsError, Result};
use crate::models::Appointment;
use crate::support::{keys, lock, time};

/// Creates one appointment per occurrence of a rule, linked by a shared recurrence group (the
/// PHP `ScheduleRecurringAppointmentAction`). The rule is expanded in the appointment's own zone,
/// so a weekly 09:00 stays 09:00 local across a daylight-saving change. The series is
/// all-or-nothing: if any occurrence fails (a conflict in a later week, say), none is kept and,
/// as the events wait for the commit, none of their events fire.
#[derive(Debug, Clone, Copy, Default)]
pub struct ScheduleRecurringAppointment {
    create: CreateAppointment,
}

impl ScheduleRecurringAppointment {
    /// The action.
    #[must_use]
    pub fn new() -> Self {
        Self {
            create: CreateAppointment::new(),
        }
    }

    /// The series, in order.
    ///
    /// # Errors
    ///
    /// An invalid rule, or any error of [`CreateAppointment`] for one occurrence.
    pub async fn execute(&self, data: AppointmentData, rule: &RecurrenceRule) -> Result<Vec<Appointment>> {
        rule.validate()?;
        let participants = data
            .participants
            .iter()
            .map(|participant| keys::normalised(&participant.participant))
            .collect::<Result<Vec<_>>>()?;
        let config = AppointmentsConfig::current();
        let name = match &data.timezone {
            Some(timezone) => timezone.clone(),
            None => config.default_timezone()?,
        };
        let zone = time::zone(&name).ok_or(AppointmentsError::InvalidTimezone { zone: name })?;
        lock::transaction(&participants, async || {
            let group = laravel::str::uuid();
            let start = time::whole_second(data.starts_at).to_zoned_datetime(zone.clone());
            let mut series = Vec::new();
            for occurrence in ExpandRecurrence::with_config(config.clone()).execute(&start, rule)? {
                let occurrence = data.for_occurrence(occurrence.timestamp(), Some(group));
                series.push(Box::pin(self.create.execute(occurrence)).await?);
            }
            Ok(series)
        })
        .await
    }
}
