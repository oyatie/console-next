//! HrService::draft_exit_approval.
//! Handler body moved verbatim from `app/src/hr.rs` (R2-exits).

use console_hr_domain::exits::case::ExitCaseContext;
use console_hr_domain::text::normalize_optional_limited_text;
use console_kernel_core::{AuditEvent, KernelError};
use console_platform_authz::{Feature, Principal};
use console_platform_db::with_audits;
use serde_json::json;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use crate::exits::audit::exit_case_audit_event;
use crate::exits::payloads::build_exit_approval_payload;
use crate::exits::queries::load_exit_case_by_id;
use crate::exits::reader::shown_one;
use crate::exits::seen_figures::refuse_unseen_in_tx;
use crate::exits::settlement::with_ordinary_wage_basis;
use crate::exits::settlement_store::{
    inputs_fingerprint, stale_inputs, upsert_exit_settlement_package,
};
use crate::exits::settling::authorize_settlement;
use crate::exits::store::load_exit_case_context;
use crate::exits::types::{DraftEmployeeExitApprovalRequest, EmployeeExitCaseResponse};
use crate::lifecycle::rules::lifecycle_refusal;
use crate::own_record::own_record_guard;
use crate::{HrError, HrService};

impl HrService {
    pub async fn draft_exit_approval(
        &self,
        principal: Principal,
        case_id: Uuid,
        body: DraftEmployeeExitApprovalRequest,
    ) -> Result<EmployeeExitCaseResponse, HrError> {
        let actor = principal.user_id;
        let org = principal.org_id;
        let org_uuid = *org.as_uuid();
        let note = normalize_optional_limited_text(body.note, 1000, "note")?;

        let exit_case = with_audits::<_, _, HrError>(&self.pool, org, |tx| {
        Box::pin(async move {
            // The person (the contract writer's lock), then the case: no contract lands between the check of
            // what the figures were computed from and the commit.
            let context = load_exit_case_context(tx, org_uuid, case_id, true).await?;
            authorize_settlement(tx, &principal, context.branch_id, context.employee_id).await?;
            own_record_guard(tx, org, actor, context.employee_id, Feature::ExitSettlementManage).await?;
            if !matches!(
                context.status.as_str(),
                "HQ_CONFIRMED" | "SETTLEMENT_READY" | "APPROVAL_DRAFTED"
            ) {
                return Err(HrError::from_kernel(KernelError::invalid_transition(
                    "exit approval draft requires HQ confirmation first",
                )));
            }
            let seen = body.expected_generated_at;
            refuse_unseen_in_tx(tx, org_uuid, case_id, seen).await?;

            // A filed settlement means the employee has left: submit waits for
            // the exit to take effect (a SCHEDULED exit stays withdrawable by
            // rejecting the case; a failed one is for rejecting).
            if body.submit {
                let exit_state: Option<String> = sqlx::query_scalar(
                    "SELECT l.state FROM employee_exit_cases c \
                     JOIN employee_lifecycle_events l \
                       ON l.id = c.exit_lifecycle_event_id AND l.org_id = c.org_id \
                     WHERE c.org_id = $1 AND c.id = $2",
                )
                .bind(org_uuid)
                .bind(case_id)
                .fetch_optional(tx.as_mut())
                .await?;
                if exit_state.is_some_and(|state| state != "APPLIED") {
                    return Err(lifecycle_refusal(
                        "the exit has not taken effect; submit the settlement once the employee has exited",
                    ));
                }
            }
            let existing_ready_package_id = if body.settlement_input.is_none() {
                sqlx::query_scalar::<_, Uuid>(
                    r#"
                    SELECT id
                    FROM employee_exit_settlement_packages
                    WHERE org_id = $1
                      AND exit_case_id = $2
                      AND severance_pay_won IS NOT NULL
                      AND CARDINALITY(missing_source_fields) = 0
                    ORDER BY updated_at DESC, generated_at DESC
                    LIMIT 1
                    "#,
                )
                .bind(org_uuid)
                .bind(case_id)
                .fetch_optional(tx.as_mut())
                .await?
            } else {
                None
            };
            // Figures computed before their contract, service dates or wage figures changed are never
            // filed as they stand; nor are figures computed before what they came from was kept, which
            // are refused by a reason of their own. A package without wage figures (severance not
            // payable) loses nothing when computed again, so a draft computes it; otherwise the request
            // is refused, and sending the wage figures again computes the package anew.
            let mut current_package_id = None;
            if let Some(package_id) = existing_ready_package_id {
                let (computed_from, keeps_wage_figures): (Option<String>, bool) = sqlx::query_as(
                    "SELECT statutory_basis ->> 'inputs_fingerprint', \
                            num_nonnulls(average_wage_period_start, average_wage_period_end, \
                                         average_wage_calendar_days, average_wage_total_won, \
                                         monthly_ordinary_wage_won) > 0 \
                     FROM employee_exit_settlement_packages WHERE org_id = $1 AND id = $2",
                )
                .bind(org_uuid)
                .bind(package_id)
                .fetch_one(tx.as_mut())
                .await?;
                let now = inputs_fingerprint(tx, org_uuid, &context, package_id).await?;
                if computed_from.as_deref() == Some(now.as_str()) {
                    current_package_id = Some(package_id);
                } else if body.submit || keeps_wage_figures {
                    return Err(stale_inputs(computed_from.as_deref()));
                }
            }
            let package_id = match current_package_id {
                Some(package_id) => package_id,
                None => {
                    // A severance run bound to these figures pays them: computing them again waits until
                    // that run is rejected, so the figures paid and the figures on record never part.
                    let bound: bool = sqlx::query_scalar(
                        "SELECT EXISTS (SELECT 1 FROM payroll_exit_payment_statements s JOIN payroll_draft_runs r \
                         ON r.org_id = s.org_id AND r.id = s.run_id WHERE s.org_id = $1 AND s.case_id = $2 \
                         AND s.component = 'SEVERANCE_PAY' AND s.superseded_at IS NULL AND r.status <> 'REJECTED')",
                    )
                    .bind(org_uuid)
                    .bind(case_id)
                    .fetch_one(tx.as_mut())
                    .await?;
                    if bound {
                        return Err(HrError::from_kernel(KernelError::conflict(
                            "a severance run already pays these figures; reject it before computing them again",
                        )));
                    }
                    upsert_exit_settlement_package(
                        tx,
                        org_uuid,
                        case_id,
                        body.settlement_input.clone(),
                    )
                    .await?
                }
            };
            let package_ready = sqlx::query(
                r#"
                SELECT severance_pay_won, missing_source_fields,
                       monthly_ordinary_wage_won, ordinary_daily_wage_won,
                       statutory_daily_wage_milliwon,
                       statutory_basis -> 'ordinary_daily_wage' AS daily_wage
                FROM employee_exit_settlement_packages
                WHERE org_id = $1 AND id = $2
                "#,
            )
            .bind(org_uuid)
            .bind(package_id)
            .fetch_one(tx.as_mut())
            .await?;
            let severance_pay_won: Option<i64> = package_ready.try_get("severance_pay_won")?;
            let missing_source_fields: Vec<String> =
                package_ready.try_get("missing_source_fields")?;
            if severance_pay_won.is_none() || !missing_source_fields.is_empty() {
                // A draft without wage figures keeps the package it computed (one needing them has none
                // to lose) and takes the case back to the settlement step, so the form asks for them.
                if !body.submit && body.settlement_input.is_none() {
                    sqlx::query(
                        "UPDATE employee_exit_settlement_packages SET approval_payload = '{}'::jsonb \
                         WHERE org_id = $1 AND id = $2",
                    )
                    .bind(org_uuid)
                    .bind(package_id)
                    .execute(tx.as_mut())
                    .await?;
                    sqlx::query(
                        "UPDATE employee_exit_cases SET status = 'HQ_CONFIRMED', updated_at = now() \
                         WHERE org_id = $1 AND id = $2",
                    )
                    .bind(org_uuid)
                    .bind(case_id)
                    .execute(tx.as_mut())
                    .await?;
                    let done = Done { principal: &principal, context: &context, package_id, submit: false, has_input: false };
                    return done.record(tx, "employee.exit.settlement_recomputed").await;
                }
                return Err(HrError::validation(
                    "exit settlement requires complete wage source fields before approval draft",
                ));
            }
            // Figures this request computed itself were on no screen: they are not filed either.
            if body.submit && body.settlement_input.is_none() {
                refuse_unseen_in_tx(tx, org_uuid, case_id, seen).await?;
            }

            // Embed the ordinary wage basis into the filed approval document too (0093
            // review HIGH #2), from the same persisted columns the digest covers,
            // so a read-path digest recompute stays consistent.
            let approval_payload = with_ordinary_wage_basis(
                build_exit_approval_payload(&context, note.as_deref()),
                package_ready.try_get("monthly_ordinary_wage_won")?,
                package_ready.try_get("ordinary_daily_wage_won")?,
                package_ready.try_get("statutory_daily_wage_milliwon")?,
                package_ready
                    .try_get::<Option<serde_json::Value>, _>("daily_wage")?
                    .as_ref(),
            );
            let package_status = if body.submit {
                "SUBMITTED"
            } else {
                "APPROVAL_DRAFTED"
            };
            sqlx::query(
                r#"
                UPDATE employee_exit_settlement_packages
                SET status = $3,
                    approval_payload = $4,
                    submitted_by = CASE WHEN $5 THEN $6 ELSE submitted_by END,
                    submitted_at = CASE WHEN $5 THEN now() ELSE submitted_at END,
                    -- Atomic re-uncertification (0093 HIGH): approval_payload is a
                    -- certification-covered field, so writing it invalidates any
                    -- prior certification in the same statement.
                    certification_status = 'UNCERTIFIED_DRAFT',
                    certification_artifact = NULL,
                    certified_package_digest = NULL,
                    updated_at = now()
                WHERE org_id = $1 AND id = $2
                "#,
            )
            .bind(org_uuid)
            .bind(package_id)
            .bind(package_status)
            .bind(approval_payload)
            .bind(body.submit)
            .bind(*actor.as_uuid())
            .execute(tx.as_mut())
            .await?;

            sqlx::query(
                r#"
                UPDATE employee_exit_cases
                SET status = $3,
                    approval_submitted_by = CASE WHEN $4 THEN $5 ELSE approval_submitted_by END,
                    approval_submitted_at = CASE WHEN $4 THEN now() ELSE approval_submitted_at END,
                    updated_at = now()
                WHERE org_id = $1 AND id = $2
                "#,
            )
            .bind(org_uuid)
            .bind(case_id)
            .bind(if body.submit {
                "SUBMITTED"
            } else {
                "APPROVAL_DRAFTED"
            })
            .bind(body.submit)
            .bind(*actor.as_uuid())
            .execute(tx.as_mut())
            .await?;

            let has_input = body.settlement_input.is_some();
            let done = Done { principal: &principal, context: &context, package_id, submit: body.submit, has_input };
            done.record(tx, "employee.exit.approval_draft").await
        })
    })
    .await?;

        Ok(exit_case)
    }
}

/// What a draft request did, recorded once its work is done.
struct Done<'a> {
    principal: &'a Principal,
    context: &'a ExitCaseContext,
    package_id: Uuid,
    submit: bool,
    has_input: bool,
}

impl Done<'_> {
    /// Decides the case's items from the figures now saved (a filed settlement settles whether severance is
    /// owed), and records where the case went from and to, and the package's status, as they now stand.
    async fn record(
        self,
        tx: &mut Transaction<'_, Postgres>,
        action: &'static str,
    ) -> Result<(EmployeeExitCaseResponse, Vec<AuditEvent>), HrError> {
        let (org_uuid, case_id) = (*self.principal.org_id.as_uuid(), self.context.id);
        crate::cases::open::initialise(tx, org_uuid, case_id).await?;
        let (package_status, certification_status): (String, String) = sqlx::query_as(
            "SELECT status, certification_status FROM employee_exit_settlement_packages WHERE org_id = $1 AND id = $2",
        )
        .bind(org_uuid)
        .bind(self.package_id)
        .fetch_one(tx.as_mut())
        .await?;
        let exit_case = load_exit_case_by_id(tx, org_uuid, case_id).await?;
        let event = exit_case_audit_event(
            self.principal.user_id,
            self.principal.org_id,
            action,
            self.context,
            json!({
                "exit_case_id": case_id,
                "submit": self.submit,
                "has_settlement_input": self.has_input,
                "from_status": self.context.status,
                "to_status": exit_case.status,
                "package_status": package_status,
                "certification_status": certification_status,
            }),
        )?;
        Ok((shown_one(tx, self.principal, exit_case).await?, vec![event]))
    }
}
