//! Scheduled appointments: applies lifecycle events whose
//! effective date has arrived in Asia/Seoul. The HR module owns the locked,
//! tenant-armed, audited apply; app composition owns this loop's lifetime.
//! The same tick re-locks expired period unlock windows (BW-15), resumes
//! import apply jobs whose driver died (W11) and, in the worker role only
//! (lane correction #14), tombstones voided registrations past their
//! retention (MR-26), runs the daily lifecycle case clock tick (LC-B3) and
//! prunes old pre-auth rate-limit windows.
//!
//! Runs in BOTH the api and the worker role: the dev/E2E launcher starts only
//! the api role, and every due event is claimed with `FOR UPDATE SKIP LOCKED`
//! and re-checked as still SCHEDULED, so any number of replicas apply each
//! event exactly once.
//!
//! # Deterministic apply for E2E (debug or e2e-test-support builds only)
//!
//! `CONSOLE_DEV_LIFECYCLE_TODAY_FILE=<path>`, read once at start, makes this
//! loop tick every second and apply events due on
//! `max(real KST today, the YYYY-MM-DD in <path>)`. A missing, empty or
//! unreadable file means the real date, and the clock never moves backwards.
//! Only this loop's notion of "today" moves: scheduling, validation and every
//! other date check keep the real KST date, so an E2E schedules an event for
//! tomorrow as usual, writes tomorrow's date into the file, and sees the event
//! APPLIED within a tick. Deployable release builds compile out the override
//! and ignore the variable (and log that they did).

use std::time::Duration;

use time::Date;
use tokio::sync::watch;

mod tenant_erase;
use tenant_erase::{run_tenant_erase_tick, should_erase};

const DEV_TODAY_FILE_ENV: &str = "CONSOLE_DEV_LIFECYCLE_TODAY_FILE";

pub struct LifecycleScheduleHandle {
    shutdown_tx: watch::Sender<bool>,
}

impl LifecycleScheduleHandle {
    pub fn shutdown(&self) {
        let _ = self.shutdown_tx.send(true);
    }
}

pub(crate) struct S3PurgeTargets {
    pub store: std::sync::Arc<dyn console_platform_storage::S3ObjectStore>,
    #[cfg(feature = "workorder")]
    pub evidence: Option<
        console_platform_storage::EvidenceService<console_platform_storage::SeaweedS3Storage>,
    >,
    pub primary_bucket: String,
    pub replica_bucket: Option<String>,
}

/// Periodic schedulers run on the dedicated `worker` role in production.
/// Debug and `e2e-test-support` builds also run them in single-process `api`
/// mode because the local dev/E2E launcher does not start a separate worker.
const fn should_run_periodic_schedulers(worker: bool, dev_single_process: bool) -> bool {
    worker || dev_single_process
}

#[must_use]
pub fn spawn(
    pool: sqlx::PgPool,
    worker: bool,
    force_pool: Option<sqlx::PgPool>,
    s3_purge_targets: Option<S3PurgeTargets>,
    nts: std::sync::Arc<console_entity_adapter_nts::NtsClient>,
    rrn_vault: Option<std::sync::Arc<dyn console_hr_domain::import::rrn_value::RrnVault>>,
    #[cfg(feature = "mail")] mail_cipher: Option<
        std::sync::Arc<dyn console_comms_application::CredentialCipher>,
    >,
) -> LifecycleScheduleHandle {
    let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
    let dev_single_process = cfg!(any(debug_assertions, feature = "e2e-test-support"));
    if !should_run_periodic_schedulers(worker, dev_single_process) {
        tracing::info!("periodic lifecycle schedulers gated to worker role");
        return LifecycleScheduleHandle { shutdown_tx };
    }
    let today_file = dev_today_file();
    let period = if today_file.is_some() {
        Duration::from_secs(1)
    } else {
        Duration::from_secs(60)
    };
    tokio::spawn(async move {
        // LC-B3: the day the case clock tick last finished in every tenant.
        let mut case_clock_day: Option<Date> = None;
        let mut staged_ttl_day: Option<Date> = None;
        let mut erasure: Option<tokio::task::JoinHandle<()>> = None;
        let mut ticker = tokio::time::interval(period);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                changed = shutdown_rx.changed() => {
                    if changed.is_err() || *shutdown_rx.borrow() { break; }
                }
                _ = ticker.tick() => {
                    let override_date = match &today_file {
                        Some(path) => tokio::fs::read_to_string(path).await.ok(),
                        None => None,
                    };
                    let today = effective_today(crate::hr::today_kst(), override_date.as_deref());
                    match crate::hr::apply_due_lifecycle_events(&pool, today).await {
                        Ok(0) => {},
                        Ok(settled) => tracing::info!(settled, "scheduled lifecycle events settled"),
                        Err(error) => tracing::warn!(%error, "scheduled lifecycle event run failed"),
                    }
                    if let Err(error) = console_platform_access::pending::activate_due(&pool, &console_kernel_core::SystemClock).await {
                        tracing::error!(?error, "pending grant scheduler failed");
                    }
                    crate::workplace_close_schedule::tick(&pool, today).await;
                    crate::registration_check_schedule::tick(&pool, nts.clone()).await;
                    crate::org_change_schedule::tick(&pool, today).await;
                    crate::requests::tick(&pool).await;
                    if let Err(error)=console_platform_rest::expire_support_sessions(&pool).await {
                        tracing::error!(%error,"support session expiry failed");
                    }
                    // BW-15: expired unlock windows get their successor lock row.
                    match crate::lifecycle::period_relock::relock_due(&pool).await {
                        Ok(0) => {},
                        Ok(relocked) => tracing::info!(relocked, "expired period unlocks re-locked"),
                        Err(error) => tracing::warn!(%error, "period re-lock run failed"),
                    }
                    // W11: an import apply job whose driver died (both roles; the
                    // claim is SKIP LOCKED, so replicas never drive one twice).
                    match console_hr_adapter_postgres::HrService::new(pool.clone())
                        .with_rrn_vault(rrn_vault.clone())
                        .with_org_units(crate::entity_wiring::org_unit_port())
                        .resume_stale_applies()
                        .await
                    {
                        Ok(0) => {},
                        Ok(resumed) => tracing::info!(resumed, "stale import apply jobs resumed"),
                        Err(error) => tracing::warn!(%error, "stale import apply resume failed"),
                    }
                    let rollbacks = console_hr_adapter_postgres::HrService::new(pool.clone())
                        .with_org_units(crate::entity_wiring::org_unit_port());
                    match rollbacks.resume_import_rollbacks().await {
                        Ok(0) => {},
                        Ok(resumed) => tracing::info!(resumed, "import rollback jobs resumed"),
                        Err(error) => tracing::warn!(code=error.code, "import rollback resume failed"),
                    }
                    match rollbacks.resume_setup_resets().await {
                        Ok(0) => {},
                        Ok(resumed) => tracing::info!(resumed, "start-over jobs resumed"),
                        Err(error) => tracing::warn!(code=error.code, "start-over resume failed"),
                    }
                    // CAP-04: a bulk job of appointments whose driver died is finished
                    // from what committed.
                    match console_hr_adapter_postgres::HrService::new(pool.clone()).finish_stale_bulk_lifecycle_jobs().await {
                        Ok(0) => {},
                        Ok(finished) => tracing::info!(finished, "stale bulk lifecycle jobs finished"),
                        Err(error) => tracing::warn!(%error, "stale bulk lifecycle job pass failed"),
                    }
                    // A bulk job of people with no batch for a minute (its driver died, or none was free at
                    // submit) gets a driver; each batch is its own transaction, so it goes on from what committed.
                    match console_hr_adapter_postgres::HrService::new(pool.clone()).resume_bulk_jobs().await {
                        Ok(0) => {},
                        Ok(resumed) => tracing::info!(resumed, "bulk jobs resumed"),
                        Err(error) => tracing::warn!(%error, "bulk job resume pass failed"),
                    }
                    // A number the release before this one brought in left the birth date empty, and it may still run beside.
                    match console_hr_adapter_postgres::HrService::new(pool.clone()).fill_birth_dates_from_numbers().await {
                        Ok(0) => {},
                        Ok(filled) => tracing::info!(filled, "birth dates filled from the registration numbers on file"),
                        Err(error) => tracing::warn!(error = %error.message, "birth date pass failed"),
                    }
                    // A large company takes minutes, and the other customers' steps do not wait for it.
                    if should_erase(worker, dev_single_process, force_pool.is_some())
                        && erasure.as_ref().is_none_or(tokio::task::JoinHandle::is_finished) {
                        // A server on a test date has no nightly release to keep clear of.
                        let any_hour = today_file.is_some();
                        let (pool, force_pool) = (pool.clone(), force_pool.clone());
                        erasure = Some(tokio::spawn(async move {
                            run_tenant_erase_tick(&pool, force_pool.as_ref(), any_hour).await;
                        }));
                    }
                    // MR-26: voided registrations past people.void_pii_retention
                    // become tombstones. Worker role only (lane correction #14).
                    if worker {
                        if let Some(targets) = &s3_purge_targets {
                            match console_platform_provisioning::PlatformProvisioner::drain_erased_tenant_objects(
                                &pool,
                                &*targets.store,
                                &targets.primary_bucket,
                                targets.replica_bucket.as_deref(),
                            )
                            .await
                            {
                                Ok(stats) if stats.deleted == 0 && stats.deferred_worm == 0 && stats.retried == 0 => {}
                                Ok(stats) => tracing::info!(
                                    deleted = stats.deleted,
                                    deferred_worm = stats.deferred_worm,
                                    retried = stats.retried,
                                    "erased tenant S3 outbox pass complete"
                                ),
                                Err(error) => tracing::warn!(%error, "erased tenant S3 outbox drain failed"),
                            }
                            // A destroyed person's photo objects, after the destroy committed.
                            let (store, bucket) = (&targets.store, &targets.primary_bucket);
                            match console_hr_adapter_postgres::HrService::new(pool.clone())
                                .drain_photo_purges(|key| store.purge_object(bucket.clone(), key))
                                .await
                            {
                                Ok(stats) if stats.purged == 0 && stats.retried == 0 => {}
                                Ok(stats) => tracing::info!(purged = stats.purged, retried = stats.retried, "destroyed people's photos purged"),
                                Err(error) => tracing::warn!(code = error.code, "photo purge run failed"),
                            }
                            #[cfg(feature = "workorder")]
                            if let Some(evidence) = &targets.evidence {
                                drain_replica_retries(&pool, evidence).await;
                            }
                        }
                        match console_hr_adapter_postgres::HrService::new(pool.clone())
                            .destroy_due_void_pii()
                            .await
                        {
                            Ok(0) => {},
                            Ok(destroyed) => tracing::info!(destroyed, "voided registrations tombstoned"),
                            Err(error) => tracing::warn!(error = %error.message, "void PII destruction run failed"),
                        }
                        // LC-B3: once per KST day, case due dates and the due/overdue
                        // change events (replica-safe: the day is claimed per tenant).
                        if case_clock_day != Some(today) {
                            match run_case_clock_tick(&pool, today).await {
                                Ok(changed) => {
                                    case_clock_day = Some(today);
                                    if changed > 0 {
                                        tracing::info!(changed, "lifecycle case clocks ticked");
                                    }
                                }
                                Err(error) => tracing::warn!(%error, "lifecycle case clock tick failed"),
                            }
                        }
                        // Once per KST day: company names against the placements; and a run never applied loses its
                        // staged import values at the TTL, though its tenant never previews again.
                        if staged_ttl_day != Some(today) {
                            console_hr_adapter_postgres::HrService::new(pool.clone()).compare_companies_with_placements().await;
                            match console_hr_adapter_postgres::HrService::new(pool.clone())
                                .purge_expired_import_stages()
                                .await
                            {
                                Ok(()) => staged_ttl_day = Some(today),
                                Err(error) => tracing::warn!(%error, "staged import TTL pass failed"),
                            }
                        }
                        // Clock recovery requests not applied within their 24 hours.
                        match console_platform_rest::purge_expired_clock_recovery(&pool).await {
                            Ok(0) => {},
                            Ok(purged) => tracing::info!(purged, "expired clock recovery requests purged"),
                            Err(error) => tracing::warn!(%error, "clock recovery purge failed"),
                        }
                        // R5: pre-auth rate-limit windows older than an hour.
                        match console_platform_auth_rest::prune_rate_limit_windows(&pool).await {
                            Ok(0) => {},
                            Ok(pruned) => tracing::debug!(pruned, "auth rate-limit windows pruned"),
                            Err(error) => tracing::warn!(%error, "auth rate-limit prune failed"),
                        }
                        if let Some(vault) = rrn_vault.clone() {
                            match console_hr_adapter_postgres::HrService::new(pool.clone())
                                .backfill_rrn_blind_indexes(vault)
                                .await
                            {
                                Ok(0) => {}
                                Ok(updated) => tracing::info!(updated, "employee RRN blind indexes backfilled"),
                                Err(error) => tracing::warn!(error = %error.message, "employee RRN blind-index backfill failed"),
                            }
                        }
                        crate::crypto_reseal::run_worker_tick(
                            &pool,
                            rrn_vault.clone(),
                            #[cfg(feature = "mail")]
                            mail_cipher.clone(),
                        )
                        .await;
                    }
                }
            }
        }
    });
    LifecycleScheduleHandle { shutdown_tx }
}

#[cfg(all(test, feature = "test-postgres"))]
mod tenant_erase_tests;

#[cfg(feature = "workorder")]
async fn drain_replica_retries(
    pool: &sqlx::PgPool,
    service: &console_platform_storage::EvidenceService<console_platform_storage::SeaweedS3Storage>,
) {
    let tenants = sqlx::query_scalar::<_, uuid::Uuid>(
        "SELECT id FROM platform_list_organizations() ORDER BY id",
    )
    .fetch_all(pool) // rls-arming: ok platform tenant enumeration, followed by scoped replica reads.
    .await;
    match tenants {
        Ok(tenants) => {
            for id in tenants {
                let org = console_kernel_core::OrgId::from_uuid(id);
                if let Err(error) = console_platform_request_context::scope_org(
                    org,
                    service.retry_due_replicas(org),
                )
                .await
                {
                    tracing::warn!(%error, "evidence replica retry failed");
                }
            }
        }
        Err(error) => tracing::warn!(%error, "replica retry tenant enumeration failed"),
    }
}

async fn run_case_clock_tick(pool: &sqlx::PgPool, today: Date) -> Result<usize, String> {
    let register = console_compliance_adapter_postgres::PgComplianceStore::new(pool.clone())
        .statutory_register()
        .await
        .map_err(|error| error.to_string())?;
    console_hr_adapter_postgres::HrService::new(pool.clone())
        .run_case_clock_tick(today, &register)
        .await
}

#[cfg(any(debug_assertions, feature = "e2e-test-support"))]
fn dev_today_file() -> Option<std::path::PathBuf> {
    let path = std::env::var_os(DEV_TODAY_FILE_ENV).filter(|value| !value.is_empty())?;
    tracing::warn!(
        path = %std::path::Path::new(&path).display(),
        "{DEV_TODAY_FILE_ENV} is set: scheduled lifecycle events apply on the date in that file (test build only)"
    );
    Some(path.into())
}

#[cfg(not(any(debug_assertions, feature = "e2e-test-support")))]
fn dev_today_file() -> Option<std::path::PathBuf> {
    if std::env::var_os(DEV_TODAY_FILE_ENV).is_some() {
        tracing::error!(
            "{DEV_TODAY_FILE_ENV} is ignored: the lifecycle date override requires a debug or e2e-test-support build"
        );
    }
    None
}

/// The date the applier treats as today: the later of the real KST date and a
/// readable `YYYY-MM-DD` override. Never earlier than the real date.
fn effective_today(real: Date, override_date: Option<&str>) -> Date {
    override_date
        .and_then(|text| {
            Date::parse(
                text.trim(),
                &time::format_description::well_known::Iso8601::DATE,
            )
            .ok()
        })
        .map_or(real, |date| date.max(real))
}

#[cfg(test)]
mod tests {
    use super::{effective_today, should_run_periodic_schedulers};
    use time::macros::date;

    #[test]
    fn periodic_schedulers_gate_to_worker_in_release_and_allow_single_process_dev() {
        assert!(should_run_periodic_schedulers(true, false));
        assert!(should_run_periodic_schedulers(true, true));
        assert!(!should_run_periodic_schedulers(false, false));
        assert!(should_run_periodic_schedulers(false, true));
    }

    #[test]
    fn override_only_moves_the_date_forward() {
        let real = date!(2026 - 10 - 01);
        assert_eq!(effective_today(real, None), real);
        assert_eq!(effective_today(real, Some("")), real);
        assert_eq!(effective_today(real, Some("not a date")), real);
        assert_eq!(
            effective_today(real, Some("2026-10-02\n")),
            date!(2026 - 10 - 02)
        );
        assert_eq!(effective_today(real, Some("2026-09-01")), real);
    }

    #[test]
    fn clock_file_is_available_only_in_test_builds() {
        use std::process::Command;
        const CHILD: &str = "CONSOLE_TEST_LIFECYCLE_CLOCK_CHILD";
        if std::env::var_os(CHILD).is_some() {
            let expected = if cfg!(any(debug_assertions, feature = "e2e-test-support")) {
                std::env::var_os(super::DEV_TODAY_FILE_ENV)
                    .filter(|value| !value.is_empty())
                    .map(Into::into)
            } else {
                None
            };
            assert_eq!(super::dev_today_file(), expected);
            return;
        }
        for path in ["", "test-clock"] {
            let status = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "lifecycle_schedule::tests::clock_file_is_available_only_in_test_builds",
                    "--nocapture",
                ])
                .env(CHILD, "1")
                .env(super::DEV_TODAY_FILE_ENV, path)
                .status()
                .unwrap();
            assert!(status.success());
        }
    }
}
