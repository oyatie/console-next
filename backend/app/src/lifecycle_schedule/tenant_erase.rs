// SPDX-License-Identifier: LicenseRef-Proprietary
//! The erasure step of the tick: one due company, what is overdue, and the unsent proofs.
use console_platform_provisioning::PlatformProvisioner;

/// A dev or test build is one process, so its API erases. A release API holds the connection too, but never erases.
pub(super) const fn should_erase(worker: bool, dev_single_process: bool, connected: bool) -> bool {
    worker || (dev_single_process && connected)
}

pub(super) async fn run_tenant_erase_tick(
    pool: &sqlx::PgPool,
    force_pool: Option<&sqlx::PgPool>,
    any_hour: bool,
) {
    if let Some(force_pool) = force_pool {
        let ran = match PlatformProvisioner::erasure_may_start(force_pool).await {
            Ok(may_start) if any_hour || may_start => {
                PlatformProvisioner::run_due_tenant_erases(force_pool).await
            }
            Ok(_) => Ok(0),
            Err(error) => Err(error),
        };
        match ran {
            Ok(erased) => {
                metrics::counter!("console_platform_tenant_erase_total", "action" => "run")
                    .increment(erased.cast_unsigned())
            }
            Err(error) => tracing::error!(%error, "tenant erasure worker failed"),
        }
    }
    match PlatformProvisioner::overdue_tenant_erases(pool).await {
        Ok(overdue) => {
            metrics::gauge!("console_platform_tenant_erase_overdue").set(overdue.len() as f64);
            for erase in overdue.iter().filter(|erase| erase.fresh) {
                tracing::error!(target_org = %erase.target_org_id, failure = erase.failure.as_deref(), "tenant erasure failed");
            }
        }
        Err(error) => tracing::error!(%error, "overdue tenant erasures could not be read"),
    }
    if let Err(error) = PlatformProvisioner::emit_pending_erase_witnesses(pool).await {
        tracing::warn!(%error, "tenant erasure witness log emission failed");
    }
}

#[cfg(test)]
mod tests {
    use super::should_erase;

    #[test]
    fn a_release_api_never_erases_and_a_single_process_build_needs_the_connection() {
        for connected in [false, true] {
            for single_process in [false, true] {
                assert!(should_erase(true, single_process, connected));
            }
            assert!(!should_erase(false, false, connected));
            assert_eq!(should_erase(false, true, connected), connected);
        }
    }
}
