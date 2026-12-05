//! The service provider: config, the API, the attendance resolver, the participant models, the
//! migrations, the command and the listeners.

use std::fmt;
use std::sync::Arc;

use laravel::config::{Config, Env};
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;
use package_toolkit_for_rust_laravel::reference;

use crate::config::AppointmentsConfig;
use crate::contract::AppointmentsApi;
use crate::error::AppointmentsError;
use crate::listeners;
use crate::manager::AppointmentsManager;
use crate::resolvers::{DatabaseVerifiedAttendanceResolver, VerifiedAttendanceResolver};
use crate::support::hosts::ParticipantModels;
use crate::traits::HasAppointments;

laravel::db::migrations!(fn migrations = "database/migrations");

type Registration = Arc<dyn Fn(&ParticipantModels) + Send + Sync>;

/// Registers the package: config, the [`AppointmentsApi`], the bundled
/// [`DatabaseVerifiedAttendanceResolver`], the migrations, the `appointments:expire-approvals`
/// command, the model-event and approval listeners, and the participant models.
///
/// ```ignore
/// providers.add(AppointmentsServiceProvider::new().participant::<User>().participant::<Room>());
/// ```
///
/// A participant model must be registered for a booking that prevents conflicts (its row is
/// locked so two bookings of one person serialise) and for its ICS `ATTENDEE` name.
#[derive(Clone, Default)]
pub struct AppointmentsServiceProvider {
    models: Vec<Registration>,
}

impl fmt::Debug for AppointmentsServiceProvider {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AppointmentsServiceProvider")
            .field("participants", &self.models.len())
            .finish()
    }
}

impl AppointmentsServiceProvider {
    /// The provider, with no participant models yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers the participant model `M`.
    #[must_use]
    pub fn participant<M: HasAppointments>(mut self) -> Self {
        self.models.push(Arc::new(ParticipantModels::register::<M>));
        self
    }
}

impl ServiceProvider for AppointmentsServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        package_toolkit_for_rust_laravel::configure(config, env);
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        reference::register_default(app);
        app.instance_as(Arc::new(AppointmentsManager) as Arc<dyn AppointmentsApi>);
        // The bundled resolver; a host binds its own in `with_services`, which runs later.
        app.instance_as(Arc::new(DatabaseVerifiedAttendanceResolver) as Arc<dyn VerifiedAttendanceResolver>);
        let models = ParticipantModels::default();
        for registration in &self.models {
            registration(&models);
        }
        app.instance(models);
        app.events().listen(listeners::appointment_created);
        app.events().listen(listeners::appointment_updated);
        app.events().listen(listeners::participant_created);
        app.events().listen(listeners::participant_updated);
        app.events().listen(listeners::approval_resolved);
        if app.config().section::<AppointmentsConfig>().run_migrations {
            app.migrations().add(migrations());
        }
    }

    #[allow(clippy::unused_async_trait_impl)] // The trait is async; the checks do no I/O.
    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        app.config()
            .section::<AppointmentsConfig>()
            .validate()
            .map_err(AppointmentsError::InvalidConfiguration)?;
        Ok(())
    }
}
