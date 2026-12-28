// SPDX-License-Identifier: LicenseRef-Proprietary
//! A repeated crews command of an applied import answers its saved result.
use axum::Router;
use console_hr_adapter_postgres::HrService;
use console_hr_rest::reconcile::CREWS_PATH_TEMPLATE;
use console_platform_auth::JwtVerifier;
use console_platform_authz::Principal;
use console_platform_authz::cedar_pbac::actions::command_outcome;
use console_platform_db::command_outcomes::CommandOutcome;
use console_platform_request_context::record_access::{
    self,
    outcome::{ReadFuture, Reader},
};
use sqlx::PgPool;
use uuid::Uuid;

/// The hr routes behind the request context, reading saved outcomes as below.
pub(crate) fn with_request_context(
    router: Router,
    verifier: Option<JwtVerifier>,
    pool: PgPool,
) -> Router {
    console_platform_request_context::with_request_context(router, verifier, pool)
        .layer(axum::Extension(Reader(read_outcome)))
        .layer(axum::Extension(crate::requests::PAY_READER))
}

/// The saved crews answer is readable while the caller may still read that run's
/// crews; every other command keeps the default record check.
fn read_outcome<'a>(
    pool: &'a PgPool,
    p: &'a Principal,
    out: &'a mut CommandOutcome,
) -> ReadFuture<'a> {
    Box::pin(async move {
        let Some(run_id) = crews_run(&out.command) else {
            return record_access::all_readable(pool, p, &out.touched).await;
        };
        // The answer names people and workplaces: the preview's own gates decide.
        let readable = HrService::new(pool.clone())
            .import_crews(p.clone(), run_id, None)
            .await
            .is_ok();
        command_outcome::decide(
            &p.user_id.to_string(),
            &p.org_id.to_string(),
            false,
            readable,
        )
        .unwrap_or(false)
    })
}

/// The run a saved crews command was sent for.
fn crews_run(command: &str) -> Option<Uuid> {
    let (head, tail) = CREWS_PATH_TEMPLATE.split_once("{run_id}")?;
    let path = command.strip_prefix("POST ")?.strip_prefix(head)?;
    path.strip_suffix(tail)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::crews_run;
    use uuid::Uuid;

    #[test]
    fn only_a_saved_crews_command_names_its_run() {
        let run = Uuid::new_v4();
        assert_eq!(
            crews_run(&format!("POST /api/v1/employees/import/{run}/crews")),
            Some(run)
        );
        for other in [
            format!("GET /api/v1/employees/import/{run}/crews"),
            format!("POST /api/v1/employees/import/{run}/signoff"),
            format!("POST /api/v1/employees/import/{run}/crews [respond-async]"),
            "POST /api/v1/employees/import/not-a-run/crews".to_owned(),
        ] {
            assert_eq!(crews_run(&other), None, "{other}");
        }
    }
}
