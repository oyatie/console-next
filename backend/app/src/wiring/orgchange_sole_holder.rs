// SPDX-License-Identifier: LicenseRef-Proprietary
use console_governance_adapter_postgres::exception::{
    ExceptionRequest, GovernedWrite, consume_exception_conn, request_exception_conn,
};
use console_governance_domain::exception::{
    ExceptionSettings, RuleCode, SoleHolderMode, SubjectType,
};
use console_identity_adapter_postgres::second_person::{HolderCapability, PgHolderResolver};
use console_kernel_core::{KernelError, OrgId, UserId};
use console_orgchange_adapter_postgres::{OrgUnitWriteFuture, SoleHolderDecisionPort};
use console_platform_auth::{
    MobilePasskeyStepUpBinding, MobilePasskeyStepUpEnvelope, MobileStepUpActionKind, PasskeyService,
};
use serde_json::Value;
use sqlx::{Postgres, Transaction};
use std::time::Duration;
use uuid::Uuid;

pub(crate) struct PgSoleHolderDecisionPort(pub PasskeyService);

impl SoleHolderDecisionPort for PgSoleHolderDecisionPort {
    fn recipients<'tx>(
        &self,
        tx: &'tx mut Transaction<'_, Postgres>,
        org: OrgId,
        actor: UserId,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Vec<Uuid>, KernelError>> + Send + 'tx>,
    > {
        Box::pin(independent_recipients_in_tx(
            tx,
            org,
            actor,
            HolderCapability::OrgRead,
        ))
    }

    fn record<'tx>(
        &self,
        tx: &'tx mut Transaction<'_, Postgres>,
        actor: UserId,
        consent: Value,
        step_up: Value,
    ) -> OrgUnitWriteFuture<'tx> {
        let passkeys = self.0.clone();
        Box::pin(record_sole_holder_in_tx(
            tx, passkeys, actor, consent, step_up, ORG_CHANGE,
        ))
    }
}

/// What a sole-holder decision of one source records: its rule, the subject it names (by the
/// payload key holding its id), and the category and object kind of the notice.
pub(crate) struct SoleHolderKind {
    pub rule: RuleCode,
    pub subject_type: SubjectType,
    pub subject_key: &'static str,
    pub category: &'static str,
    pub object_kind: &'static str,
}

const ORG_CHANGE: SoleHolderKind = SoleHolderKind {
    rule: RuleCode::OrgChangeSoleHolder,
    subject_type: SubjectType::OrgChange,
    subject_key: "request_id",
    category: "org_change.sole_holder",
    object_kind: "org_change",
};

/// The people told of a sole-holder decision: every reader other than the actor's person,
/// or the actor alone when nobody else could read it.
pub(crate) async fn independent_recipients_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: UserId,
    capability: HolderCapability,
) -> Result<Vec<Uuid>, KernelError> {
    let recipients = PgHolderResolver {
        tx,
        org,
        capability,
        exclude_account: Some(*actor.as_uuid()),
        exclude_employee: None,
        include_ops: true,
        now: time::OffsetDateTime::now_utc(),
    }
    .resolve_at_most(usize::MAX)
    .await?;
    independent_of_in_tx(tx, org, actor, recipients.into_iter().collect()).await
}

/// Of `readers`, one account per person other than the actor's, or the actor alone when none
/// is left.
pub(crate) async fn independent_of_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: UserId,
    recipients: Vec<Uuid>,
) -> Result<Vec<Uuid>, KernelError> {
    let mut independent: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT ON (coalesce(u.person_id,u.id)) u.id FROM users u \
         JOIN users actor ON actor.org_id=u.org_id AND actor.id=$2 \
         WHERE u.org_id=$1 AND u.id=ANY($3) \
           AND (actor.person_id IS NULL OR u.person_id IS DISTINCT FROM actor.person_id) \
         ORDER BY coalesce(u.person_id,u.id),u.id",
    )
    .bind(org.as_uuid())
    .bind(actor.as_uuid())
    .bind(recipients)
    .fetch_all(tx.as_mut())
    .await
    .map_err(|_| KernelError::internal("notice identities unavailable"))?;
    // No independent reader: send the actor a self-receipt.
    if independent.is_empty() {
        independent.push(*actor.as_uuid());
    }
    Ok(independent)
}

/// Verifies the passkey step-up bound to the consent, then records and consumes the governed
/// exception and tells the independent readers. Returns the exception's id.
pub(crate) async fn record_sole_holder_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    passkeys: PasskeyService,
    actor: UserId,
    consent: Value,
    step_up: Value,
    kind: SoleHolderKind,
) -> Result<Uuid, KernelError> {
    let payload = &consent["payload"];
    let invalid = || KernelError::internal("sole-holder consent unavailable");
    let request: Uuid =
        serde_json::from_value(payload[kind.subject_key].clone()).map_err(|_| invalid())?;
    let binding = MobilePasskeyStepUpBinding::bound(
        MobileStepUpActionKind::ExceptionDecide,
        request,
        consent["payload_hash"]
            .as_str()
            .ok_or_else(invalid)?
            .to_owned(),
    );
    let failed = || KernelError::forbidden("step_up_failed").with_code("step_up_failed");
    let envelope: MobilePasskeyStepUpEnvelope =
        serde_json::from_value(step_up).map_err(|_| failed())?;
    let mut offered_binding = binding.clone();
    offered_binding.payload_hash = envelope.binding.payload_hash.clone();
    let assertion = passkeys
        .verify_and_record_step_up_in_tx(tx, envelope, *actor.as_uuid(), &offered_binding)
        .await
        .map_err(|_| failed())?;
    // Verify the signed offer before classifying changed consent; the transaction rolls back the assertion.
    if offered_binding != binding {
        return Err(KernelError::conflict("sole-holder consent changed")
            .with_code("lifecycle.refuse.stale_version"));
    }
    let settings = ExceptionSettings {
        approval_ttl_days: payload["approval_ttl_days"]
            .as_u64()
            .and_then(|n| u16::try_from(n).ok())
            .ok_or_else(invalid)?,
        sole_holder_mode: SoleHolderMode::StepUpNoticeReview,
        sole_holder_review_due: Duration::from_secs(
            payload["review_days"]
                .as_u64()
                .and_then(|n| n.checked_mul(86_400))
                .ok_or_else(invalid)?,
        ),
    };
    let rule = kind.rule;
    let exception = request_exception_conn(
        tx.as_mut(),
        &ExceptionRequest {
            rule,
            subject_type: kind.subject_type,
            subject_id: request,
            reason_code: "SOLE_HOLDER",
            note: payload["reason"].as_str(),
            payload,
            affected_periods: &[],
            requested_by: actor,
            step_up_assertion_id: Some(assertion),
            other_eligible_holders: payload["other_eligible_holders"]
                .as_u64()
                .ok_or_else(invalid)?,
        },
        &settings,
    )
    .await
    .map_err(governance)?;
    consume_exception_conn(
        tx.as_mut(),
        exception.id,
        &GovernedWrite {
            rule,
            subject_type: kind.subject_type,
            subject_id: request,
            payload,
            affected_periods: &[],
        },
    )
    .await
    .map_err(governance)?;
    let recipients: Vec<Uuid> =
        serde_json::from_value(consent["recipients"].clone()).map_err(|_| invalid())?;
    sqlx::query("INSERT INTO notifications(org_id,recipient_user_id,category,body,link,dedup_key) SELECT NULLIF(current_setting('app.current_org',true),'')::uuid,recipient,$5,$2,jsonb_build_object('type','object','kind',$6::text,'id',$3::uuid::text),$4 FROM unnest($1::uuid[]) recipient ON CONFLICT(org_id,recipient_user_id,dedup_key) WHERE dedup_key IS NOT NULL DO NOTHING")
    .bind(recipients).bind(payload["notice_template"].as_str().ok_or_else(invalid)?)
    .bind(request).bind(format!("{}:{}", kind.category, exception.id)).bind(kind.category).bind(kind.object_kind)
    .execute(tx.as_mut()).await.map_err(|_| invalid())?;
    Ok(exception.id)
}

fn governance(error: console_governance_adapter_postgres::PgGovernanceError) -> KernelError {
    match error {
        console_governance_adapter_postgres::PgGovernanceError::Domain(error) => error,
        console_governance_adapter_postgres::PgGovernanceError::Db(_) => {
            KernelError::internal("sole-holder exception could not be recorded")
        }
    }
}
