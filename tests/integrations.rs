//! The packages appointments build on: approvals (the booking request, the status sync, the
//! expiry command) and reviews (verified attendance).

// Host models with integer keys: the `uuid-keys` / `ulid-keys` builds run tests/participant_keys.rs.
#![cfg(not(any(feature = "uuid-keys", feature = "ulid-keys")))]

mod common;

use std::sync::Arc;

use appointments_for_rust_laravel::{
    Appointment, AppointmentsConfig, AppointmentsError, NullVerifiedAttendanceResolver, Status,
    VerifiedAttendanceResolver, appointments,
};
use approvals_for_rust_laravel::events::ApprovalRequestResolved;
use approvals_for_rust_laravel::models::{Approval, ApprovalRequest};
use approvals_for_rust_laravel::{
    ApprovalRule, ApprovalStatus, Approve, Ask, Reject, RequiresApproval, StageDefinition, approvals,
};
use common::{r, user, utc};
use laravel::model::create;
use laravel::testing::prelude::*;
use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};
use reviews_for_rust_laravel::Review;

fn create() -> Application {
    common::create()
}

async fn status_of(appointment: &Appointment) -> laravel::Result<Status> {
    Ok(Appointment::find(appointment.id).await?.expect("stored").status)
}

async fn approve(appointment: &Appointment, actor: &common::User) -> laravel::Result<()> {
    approvals()
        .await?
        .approve(Approve::new(appointment.model_ref(), r(actor)))
        .await?;
    Ok(())
}

#[laravel::test(app = create)]
async fn a_quorum_confirms_and_a_unanimous_request_waits(_app: Application) -> laravel::Result<()> {
    let (a, b, c) = (user("a").await?, user("b").await?, user("c").await?);
    let api = appointments().await?;
    let quorum = api
        .schedule("Quorum")
        .starting_at("2026-07-01 09:00")
        .require_approval_from([r(&a), r(&b), r(&c)], ApprovalRule::Quorum, Some(2))
        .create()
        .await?;
    approve(&quorum, &a).await?;
    assert_eq!(status_of(&quorum).await?, Status::Pending);
    approve(&quorum, &b).await?;
    assert_eq!(status_of(&quorum).await?, Status::Confirmed);

    let unanimous = api
        .schedule("Unanimous")
        .starting_at("2026-07-02 09:00")
        .require_approval_from([r(&a), r(&b)], ApprovalRule::Any, None)
        .approval_rule(ApprovalRule::Unanimous)
        .approval_quorum(None)
        .create()
        .await?;
    approve(&unanimous, &a).await?;
    assert_eq!(status_of(&unanimous).await?, Status::Pending);
    approve(&unanimous, &b).await?;
    assert_eq!(status_of(&unanimous).await?, Status::Confirmed);

    let plain = api
        .schedule("No approval")
        .starting_at("2026-07-03 09:00")
        .create()
        .await?;
    assert!(
        plain
            .approval_requests()
            .await
            .map_err(laravel::Error::from)?
            .is_empty()
    );
    Ok(())
}

#[laravel::test(app = create)]
async fn a_staged_pipeline_confirms_or_declines(_app: Application) -> laravel::Result<()> {
    let (reception, clinician) = (user("reception").await?, user("clinician").await?);
    let api = appointments().await?;
    let pipeline = || {
        [
            StageDefinition::new([r(&reception)]),
            StageDefinition::new([r(&clinician)]),
        ]
    };
    let staged = api
        .schedule("Staged")
        .starting_at("2026-07-01 09:00")
        .approval_stages(pipeline())
        .create()
        .await?;
    approve(&staged, &reception).await?;
    assert_eq!(status_of(&staged).await?, Status::Pending);
    approve(&staged, &clinician).await?;
    assert_eq!(status_of(&staged).await?, Status::Confirmed);

    let rejected = api
        .schedule("Rejected")
        .starting_at("2026-07-02 09:00")
        .approval_stages(pipeline())
        .reject_on_stage_rejection(true)
        .create()
        .await?;
    approvals()
        .await?
        .reject(Reject::new(rejected.model_ref(), r(&reception)))
        .await?;
    assert_eq!(status_of(&rejected).await?, Status::Declined);

    let lenient = api
        .schedule("Lenient")
        .starting_at("2026-07-03 09:00")
        .approval_stages(pipeline())
        .reject_on_stage_rejection(false)
        .create()
        .await?;
    let requests = lenient.approval_requests().await.map_err(laravel::Error::from)?;
    assert!(!requests[0].reject_on_stage_rejection);
    Ok(())
}

fn create_with_presets() -> Application {
    common::create_with(&[(
        "APPROVALS_WORKFLOWS",
        r#"{"booking": {"rule": "quorum", "quorum": 2, "required_approvers": 3},
            "clinic": {"stages": [
                {"rule": "unanimous", "required_approvers": 1, "name": "reception"},
                {"rule": "any", "required_approvers": 1, "name": "clinician"}]}}"#,
    )])
}

#[laravel::test(app = create_with_presets)]
async fn workflow_presets_open_flat_and_staged_requests(_app: Application) -> laravel::Result<()> {
    let (a, b, c) = (user("a").await?, user("b").await?, user("c").await?);
    let api = appointments().await?;
    let flat = api
        .schedule("Preset booking")
        .starting_at("2026-07-01 09:00")
        .approval_workflow("booking")
        .require_approval_from([r(&a), r(&b), r(&c)], ApprovalRule::Unanimous, None)
        .create()
        .await?;
    approve(&flat, &a).await?;
    assert_eq!(status_of(&flat).await?, Status::Pending);
    approve(&flat, &b).await?;
    assert_eq!(status_of(&flat).await?, Status::Confirmed);

    let (reception, clinician) = (user("reception").await?, user("clinician").await?);
    let staged = api
        .schedule("Clinic preset")
        .starting_at("2026-07-02 09:00")
        .approval_workflow("clinic")
        .approval_stage_approvers([vec![r(&reception)], vec![r(&clinician)]])
        .create()
        .await?;
    let stage = staged.current_stage().await.map_err(laravel::Error::from)?;
    assert_eq!(stage.and_then(|stage| stage.name), Some("reception".to_owned()));
    approve(&staged, &reception).await?;
    approve(&staged, &clinician).await?;
    assert_eq!(status_of(&staged).await?, Status::Confirmed);

    // An unknown preset refuses the booking and keeps nothing.
    let before = Appointment::query().count().await?;
    let error = api
        .schedule("Unknown preset")
        .approval_workflow("nope")
        .create()
        .await
        .expect_err("refused");
    assert!(matches!(error, AppointmentsError::Approvals(_)), "{error:?}");
    assert_eq!(Appointment::query().count().await?, before);
    Ok(())
}

async fn resolve(appointment: &Appointment, status: ApprovalStatus) -> laravel::Result<()> {
    resolve_subject(Some(appointment.model_ref()), status).await
}

async fn resolve_subject(subject: Option<ModelRef>, status: ApprovalStatus) -> laravel::Result<()> {
    let request = create!(ApprovalRequest {
        subject_type: subject.as_ref().map(|subject| subject.kind.clone()),
        subject_id: subject.and_then(|subject| match subject.id {
            RefKey::Int(id) => Some(id),
            RefKey::String(_) => None,
        }),
        rule: ApprovalRule::Unanimous,
        required_approvers: Some(1),
        status: status,
    })
    .await?;
    ApprovalRequestResolved { request }.dispatch().await
}

#[laravel::test(app = create)]
async fn the_sync_maps_every_resolution(_app: Application) -> laravel::Result<()> {
    let api = appointments().await?;
    let booking = async || api.schedule("Booking").starting_at("2026-07-01 09:00").create().await;
    let expired = booking().await?;
    resolve(&expired, ApprovalStatus::Expired).await?;
    assert_eq!(status_of(&expired).await?, Status::Cancelled);
    let cancelled = booking().await?;
    resolve(&cancelled, ApprovalStatus::Cancelled).await?;
    assert_eq!(status_of(&cancelled).await?, Status::Cancelled);
    let pending = booking().await?;
    resolve(&pending, ApprovalStatus::Pending).await?;
    assert_eq!(status_of(&pending).await?, Status::Pending);
    // Not an appointment, or no subject: nothing to sync.
    let ada = user("Ada").await?;
    resolve_subject(Some(r(&ada)), ApprovalStatus::Approved).await?;
    resolve_subject(None, ApprovalStatus::Approved).await?;
    // A trashed appointment stays as it is.
    let mut trashed = booking().await?;
    trashed.trash().await?;
    resolve(&trashed, ApprovalStatus::Approved).await?;
    assert_eq!(status_of(&trashed).await?, Status::Pending);
    // A double resolution is a no-op; a final status is never left.
    let confirmed = booking().await?;
    resolve(&confirmed, ApprovalStatus::Approved).await?;
    resolve(&confirmed, ApprovalStatus::Approved).await?;
    assert_eq!(status_of(&confirmed).await?, Status::Confirmed);
    resolve(&expired, ApprovalStatus::Approved).await?;
    assert_eq!(status_of(&expired).await?, Status::Cancelled);
    // Without a deciding actor, nothing is stamped.
    let stored = Appointment::find(confirmed.id).await?.expect("stored");
    assert!(stored.meta.is_none());
    Ok(())
}

fn create_enforcing() -> Application {
    common::create_with(&[("APPOINTMENTS_APPROVALS_ENFORCE_TRANSITIONS", "true")])
}

#[laravel::test(app = create_enforcing)]
async fn enforcing_keeps_the_sync_inside_the_matrix(_app: Application) -> laravel::Result<()> {
    let api = appointments().await?;
    let confirmed = api
        .schedule("Confirmed")
        .starting_at("2026-07-01 09:00")
        .with_status(Status::Confirmed)
        .create()
        .await?;
    // confirmed → declined is outside the matrix.
    resolve(&confirmed, ApprovalStatus::Rejected).await?;
    assert_eq!(status_of(&confirmed).await?, Status::Confirmed);
    resolve(&confirmed, ApprovalStatus::Cancelled).await?;
    assert_eq!(status_of(&confirmed).await?, Status::Cancelled);
    Ok(())
}

#[laravel::test(app = create)]
async fn the_command_lapses_only_appointment_approvals(app: Application) -> laravel::Result<()> {
    let (organiser, document) = (user("organiser").await?, user("document").await?);
    let appointment = appointments()
        .await?
        .schedule("Expiring booking")
        .starting_at("2026-07-01 09:00")
        .require_approval_from([r(&organiser)], ApprovalRule::Unanimous, None)
        .create()
        .await?;
    let past = utc("2020-01-01 00:00");
    approvals()
        .await?
        .ask(Ask::new(appointment.model_ref(), r(&organiser)).expiring_at(past))
        .await?;
    approvals()
        .await?
        .ask(Ask::new(r(&document), r(&organiser)).expiring_at(past))
        .await?;
    app.command("appointments:expire-approvals")
        .await
        .assert_successful()
        .assert_output_contains("Lapsed 1 expired approval decision(s).");
    let status = async |kind: &str| -> laravel::Result<ApprovalStatus> {
        Ok(Approval::query()
            .filter(Approval::approvable_type.eq(kind.to_owned()))
            .first_or_fail()
            .await?
            .status)
    };
    assert_eq!(status("appointment").await?, ApprovalStatus::Expired);
    assert_eq!(status("user").await?, ApprovalStatus::Pending);
    Ok(())
}

#[laravel::test(app = create)]
async fn reviews_are_verified_by_attendance(_app: Application) -> laravel::Result<()> {
    let (ada, bob) = (user("Ada").await?, user("Bob").await?);
    let api = appointments().await?;
    let mut appointment = api
        .schedule("Session")
        .starting_at("2026-07-01 09:00")
        .with_participant(r(&ada))
        .create()
        .await?;
    // Not completed yet: unverified.
    let early = appointment
        .review(r(&ada))
        .await?
        .rating(4)
        .create()
        .await
        .map_err(laravel::Error::from)?;
    assert!(!early.verified);
    appointment.confirm().await?;
    appointment.complete().await?;
    let attended = appointment
        .review(r(&ada))
        .await?
        .rating(5)
        .create()
        .await
        .map_err(laravel::Error::from)?;
    assert!(attended.verified);
    let absent = appointment
        .review(r(&bob))
        .await?
        .rating(1)
        .create()
        .await
        .map_err(laravel::Error::from)?;
    assert!(!absent.verified);
    let weird = appointment.review(ModelRef::new("user", "x")).await?;
    let _ = weird;
    let mut required = AppointmentsConfig::current();
    required.reviews_require_verified_attendance = true;
    let refused = required
        .clone()
        .scope(appointment.review(r(&bob)))
        .await
        .expect_err("refused");
    assert_eq!(
        refused.to_string(),
        format!(
            "The author did not attend appointment [{}], so it cannot be reviewed.",
            appointment.id
        )
    );
    assert!(required.scope(appointment.review(r(&ada))).await.is_ok());
    assert_eq!(Review::query().count().await?, 3);
    Ok(())
}

struct Everyone;

#[async_trait]
impl VerifiedAttendanceResolver for Everyone {
    async fn verified(
        &self,
        _author: &ModelRef,
        _appointment: &Appointment,
    ) -> appointments_for_rust_laravel::Result<bool> {
        Ok(true)
    }
}

fn create_with_null_resolver() -> Application {
    common::configure()
        .with_services(|services| {
            services.instance_as(Arc::new(NullVerifiedAttendanceResolver) as Arc<dyn VerifiedAttendanceResolver>);
        })
        .create()
}

fn create_with_custom_resolver() -> Application {
    common::configure()
        .with_services(|services| {
            services.instance_as(Arc::new(Everyone) as Arc<dyn VerifiedAttendanceResolver>);
        })
        .create()
}

#[laravel::test(app = create_with_null_resolver)]
async fn the_null_resolver_never_verifies(_app: Application) -> laravel::Result<()> {
    let ada = user("Ada").await?;
    let mut appointment = appointments()
        .await?
        .schedule("Session")
        .with_participant(r(&ada))
        .with_status(Status::Confirmed)
        .create()
        .await?;
    appointment.complete().await?;
    let review = appointment
        .review(r(&ada))
        .await?
        .rating(5)
        .create()
        .await
        .map_err(laravel::Error::from)?;
    assert!(!review.verified);
    Ok(())
}

#[laravel::test(app = create_with_custom_resolver)]
async fn a_host_resolver_wins(_app: Application) -> laravel::Result<()> {
    let appointment = appointments().await?.schedule("Session").create().await?;
    let review = appointment
        .review(ModelRef::new("user", 42))
        .await?
        .rating(5)
        .create()
        .await
        .map_err(laravel::Error::from)?;
    assert!(review.verified);
    Ok(())
}
