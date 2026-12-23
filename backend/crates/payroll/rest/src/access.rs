// SPDX-License-Identifier: LicenseRef-Proprietary
//! Payroll decisions share the canonical fact loader and the data transaction.
use console_kernel_core::{OrgId, UserId};
use console_platform_authz::Feature;
use console_platform_authz::access::{Domain, Level, NodeKind, NodeRef, action_group};
use console_platform_authz::cedar_pbac::visible::{DecisionFacts, load_facts};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use axum::http::{HeaderMap, StatusCode};
use console_payroll_adapter_postgres::pay_groups::{RlsPayGroupFacts, run_pay_group_in_tx};
use console_payroll_adapter_postgres::{PayrollRunSummary, PgPayrollStore, RegisterScope};
use console_platform_auth::{JwtVerifier, PasskeyService};
use console_platform_authz::Principal;

use crate::{PageParams, PayrollRestState, RestError, list_runs_page};

/// Tenant pay access, then the run's pay group. A run the caller may not read
/// answers exactly as one that does not exist, before any body is validated, so
/// no request can tell the two apart; one they may read but not manage refuses
/// its commands.
pub(crate) async fn require_run_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: UserId,
    feature: Feature,
    run_id: Uuid,
) -> Result<(), RestError> {
    let facts = require_pay_action_in_tx(tx, org, actor, feature).await?;
    let not_found = || RestError::new(StatusCode::NOT_FOUND, "not_found", "run not found");
    let Some(group) = run_pay_group_in_tx(tx, run_id)
        .await
        .map_err(RestError::from_store)?
        .ok_or_else(not_found)?
    else {
        return Ok(());
    };
    let allowed = visible_pay_groups(tx, &facts, feature).await?;
    if allowed.contains(&group) {
        return Ok(());
    }
    let read = Feature::PayrollRunRead;
    if feature != read && visible_pay_groups(tx, &facts, read).await?.contains(&group) {
        return Err(RestError::from_kernel(
            console_kernel_core::KernelError::forbidden(
                "payroll run commands require sensitive:edit for this pay group",
            ),
        ));
    }
    Err(not_found())
}

/// A scoped reader gets a line projection only. The command, export and
/// full-document paths keep their separate whole-run checks.
pub(crate) struct RegisterAccess {
    pub groups: Vec<Uuid>,
    pub scope: Option<RegisterScope>,
}

pub(crate) async fn register_access(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: UserId,
) -> Result<RegisterAccess, RestError> {
    use console_platform_authz::cedar_pbac::visible::PayGroupFactLoader;
    let read = Feature::PayrollRunRead;
    let facts = load_facts(tx, org, *actor.as_uuid())
        .await
        .map_err(RestError::from_kernel)?;
    let tenant = NodeRef {
        kind: NodeKind::Tenant,
        id: *org.as_uuid(),
    };
    let mut groups = visible_pay_groups(tx, &facts, read).await?;
    if facts
        .authorize(read.as_str(), tenant)
        .map_err(cedar_error)?
    {
        return Ok(RegisterAccess {
            groups,
            scope: None,
        });
    }
    let sites = facts
        .permitted_workplaces(read.as_str())
        .map_err(cedar_error)?;
    let departments = facts
        .permitted_department_placements(read.as_str())
        .map_err(cedar_error)?;
    if sites.is_empty() && departments.is_empty() {
        return Err(RestError::from_kernel(
            console_kernel_core::KernelError::forbidden("payroll register requires pay access"),
        ));
    }
    // For ordinary groups the authorized lines establish reach. A sensitive
    // group still needs the full pay + sensitive decision at its owning entity.
    groups.extend(
        RlsPayGroupFacts
            .load_pay_group_facts(tx, org)
            .await
            .map_err(RestError::from_kernel)?
            .into_iter()
            .filter(|group| !group.sensitive)
            .map(|group| group.id),
    );
    groups.sort_unstable();
    groups.dedup();
    Ok(RegisterAccess {
        groups,
        scope: Some(RegisterScope {
            workplaces: sites,
            departments: departments.into_iter().collect(),
        }),
    })
}

/// The pay groups whose runs the caller may act on with `feature`.
pub(crate) async fn visible_pay_groups(
    tx: &mut Transaction<'_, Postgres>,
    facts: &DecisionFacts,
    feature: Feature,
) -> Result<Vec<Uuid>, RestError> {
    facts
        .visible_pay_groups(tx, feature, &RlsPayGroupFacts)
        .await
        .map_err(RestError::from_kernel)
}

pub(crate) async fn require_pay_action_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: UserId,
    feature: Feature,
) -> Result<DecisionFacts, RestError> {
    let facts = load_facts(tx, org, *actor.as_uuid())
        .await
        .map_err(RestError::from_kernel)?;
    // Runs have no legal-entity scope yet; narrower grants cannot disclose tenant totals.
    let allowed = facts
        .authorize(
            feature.as_str(),
            NodeRef {
                kind: NodeKind::Tenant,
                id: *org.as_uuid(),
            },
        )
        .map_err(cedar_error)?;
    if !allowed {
        return Err(RestError::from_kernel(
            console_kernel_core::KernelError::forbidden(
                "payroll action requires tenant pay access",
            ),
        ));
    }
    Ok(facts)
}

/// Bulk payroll files (the wage ledger, the bank transfer batch) need the
/// tenant's `pay:export` grant on top of the run access the caller already
/// passed, so a role that may view pay on screen cannot download it.
pub(crate) async fn require_pay_export_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: UserId,
) -> Result<(), RestError> {
    let facts = load_facts(tx, org, *actor.as_uuid())
        .await
        .map_err(RestError::from_kernel)?;
    let allowed = facts
        .authorize(
            &action_group(Domain::Pay, Level::Export),
            NodeRef {
                kind: NodeKind::Tenant,
                id: *org.as_uuid(),
            },
        )
        .map_err(cedar_error)?;
    if !allowed {
        return Err(RestError::from_kernel(
            console_kernel_core::KernelError::forbidden(
                "payroll exports require pay:export access",
            ),
        ));
    }
    Ok(())
}

fn cedar_error(error: console_platform_authz::access::AccessEngineError) -> RestError {
    tracing::error!(%error, "payroll Cedar decision failed");
    RestError::unavailable("payroll access decision is unavailable")
}

pub(crate) async fn principal_from_headers(
    state: &PayrollRestState,
    headers: &HeaderMap,
) -> Result<Principal, RestError> {
    let verifier = state.jwt_verifier.as_ref().ok_or_else(|| {
        RestError::unavailable("JWT verification is not configured for the payroll API")
    })?;
    console_platform_request_context::resolve_principal(verifier, state.store.pool(), headers)
        .await
        .map_err(crate::rest_error_from_request_context)
}

pub(crate) async fn require_module(
    state: &PayrollRestState,
    headers: &HeaderMap,
) -> Result<(), RestError> {
    let principal = principal_from_headers(state, headers).await?;
    let store = state.store.clone();
    let (org, actor) = (principal.org_id, principal.user_id);
    console_platform_db::with_org_conn::<_, _, RestError>(state.store.pool(), org, move |tx| {
        Box::pin(async move {
            console_platform_authz::cedar_pbac::visible::require_payroll_module(
                tx,
                org,
                *actor.as_uuid(),
                &store,
            )
            .await
            .map_err(RestError::from_kernel)
        })
    })
    .await
}

pub(crate) async fn module_gate(
    axum::extract::State(state): axum::extract::State<PayrollRestState>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Result<axum::response::Response, RestError> {
    require_module(&state, request.headers()).await?;
    Ok(next.run(request).await)
}

impl PayrollRestState {
    #[must_use]
    pub fn new(store: PgPayrollStore, jwt_verifier: Option<JwtVerifier>) -> Self {
        Self {
            store,
            jwt_verifier,
            passkey_step_up: None,
            release_toggles: Vec::new(),
            account_vault: None,
        }
    }

    /// The vault the bank transfer file opens salary account numbers with.
    #[must_use]
    pub fn with_account_vault(
        mut self,
        vault: Option<std::sync::Arc<dyn console_hr_domain::import::rrn_value::RrnVault>>,
    ) -> Self {
        self.account_vault = vault;
        self
    }

    #[must_use]
    pub fn with_passkey_step_up(mut self, passkey_step_up: Option<PasskeyService>) -> Self {
        self.passkey_step_up = passkey_step_up;
        self
    }

    #[must_use]
    pub fn with_release_toggles(mut self, release_toggles: Vec<String>) -> Self {
        self.release_toggles = release_toggles;
        self
    }

    #[must_use]
    pub(crate) fn is_released(&self, name: &str) -> bool {
        self.release_toggles.iter().any(|toggle| toggle == name)
    }

    /// SSR composition helper: the same `PayrollRunRead` listing as GET `/runs`,
    /// or an empty vec (omit) when the caller is unauthenticated, unauthorized,
    /// or the listing fails. Never a 401/403 on the HTML shell.
    pub async fn visible_run_summaries(&self, headers: &HeaderMap) -> Vec<PayrollRunSummary> {
        if require_module(self, headers).await.is_err() {
            return Vec::new();
        }
        match list_runs_page(
            self,
            headers,
            PageParams {
                limit: Some(100),
                offset: Some(0),
            },
        )
        .await
        {
            Ok(page) => page.items,
            Err(_) => Vec::new(),
        }
    }
}

/// A disbursement attestation's run: held as for any run command, and a severance run goes to the
/// bank only on figures computed from the inputs on record now.
pub(crate) async fn require_run_to_disburse_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: UserId,
    run_id: Uuid,
    status: &str,
) -> Result<(), RestError> {
    require_run_in_tx(tx, org, actor, Feature::PayrollRunManage, run_id).await?;
    if status == "SUBMITTED_TO_BANK" {
        console_hr_adapter_postgres::exits::payment_run::require_current_severance_inputs(
            tx,
            *org.as_uuid(),
            run_id,
        )
        .await
        .map_err(|error| RestError::new(error.status, error.code, error.message))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use console_platform_authz::access::AccessEngineError;

    #[test]
    fn cedar_engine_errors_are_unavailable_not_permission_denials() {
        for error in [
            AccessEngineError::Schema("invalid schema".into()),
            AccessEngineError::Compile("invalid policy".into()),
            AccessEngineError::Evaluation("engine failed".into()),
            AccessEngineError::FactMissing("missing fact".into()),
        ] {
            let response = cedar_error(error);
            assert_eq!(response.status, axum::http::StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(response.code, "unavailable");
        }
    }
}
