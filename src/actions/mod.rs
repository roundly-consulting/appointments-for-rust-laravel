//! The use cases, one struct each. The manager runs them; hosts may too.

mod attach_participant;
mod create_appointment;
mod detach_participant;
mod expand_recurrence;
mod expire_appointment_approvals;
mod find_conflicts;
mod render_ics;
mod reschedule_appointment;
mod review_appointment;
mod schedule_recurring_appointment;
pub(crate) mod sync_status_from_approval;
mod transition_appointment;

pub use attach_participant::AttachParticipant;
pub use create_appointment::CreateAppointment;
pub use detach_participant::DetachParticipant;
pub use expand_recurrence::ExpandRecurrence;
pub use expire_appointment_approvals::ExpireAppointmentApprovals;
pub use find_conflicts::FindConflicts;
pub use render_ics::RenderIcs;
pub use reschedule_appointment::RescheduleAppointment;
pub use review_appointment::ReviewAppointment;
pub use schedule_recurring_appointment::ScheduleRecurringAppointment;
pub use transition_appointment::TransitionAppointment;
