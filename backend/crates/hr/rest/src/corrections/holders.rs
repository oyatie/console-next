//! The BW-29 second-person facts for an org-wide HR correction or a
//! change-request decision: identity's
//! D0.2 count of other eligible holders and the resolved
//! `authz.sole_holder.mode`. Computed here because hr-adapter may not depend
//! on identity-adapter (layer-boundary); the HR service takes them as input,
//! as governance's exception admission does.

use console_hr_adapter_postgres::corrections::{CorrectionHolders, SecondPersonContext};
use console_hr_adapter_postgres::{HrError, HrService};
use console_identity_adapter_postgres::second_person::{
    SecondPersonQuery, second_person_facts_in_tx,
};
use console_kernel_core::KernelError;
use console_platform_authz::{Feature, Principal};
use console_platform_db::with_org_conn;
use console_settings_adapter_postgres::{
    ResolvedSettings, approval_route_configured_in_tx, resolve_in_tx,
};
use console_settings_domain::{SettingKey, SettingValue};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::HrApiError;

fn setting(settings: &ResolvedSettings, key: SettingKey) -> Result<SettingValue, KernelError> {
    match settings.get(&key) {
        Some(Ok(resolved)) => Ok(resolved.value),
        _ => Err(KernelError::internal(format!(
            "setting {} did not resolve",
            key.as_str()
        ))),
    }
}

/// `policy` names the act's `approval.policy.<class>` key (decisions #26);
/// `None` for a change-request decision, which is the route itself.
pub(crate) async fn second_person_context(
    hr: &HrService,
    principal: &Principal,
    policy: Option<SettingKey>,
) -> Result<SecondPersonContext, HrApiError> {
    let record = &[Feature::EmployeeDirectoryManage];
    Ok(second_person_holding(hr, principal, policy, record)
        .await?
        .0)
}

/// The facts for a correction of these fields.
pub(crate) async fn correction_holders(
    hr: &HrService,
    principal: &Principal,
    policy: Option<SettingKey>,
    names_pay: bool,
) -> Result<CorrectionHolders, HrApiError> {
    let mut holders = CorrectionHolders::from(second_person_context(hr, principal, policy).await?);
    if names_pay {
        let both = &[Feature::EmployeeDirectoryManage, Feature::PayrollRunManage];
        let (pay, others) = second_person_holding(hr, principal, policy, both).await?;
        let deciders = hr.sensitive_pay_deciders(principal.org_id, others).await?;
        holders.sensitive_pay = (deciders.into_iter())
            .map(|(company, other_eligible_holders)| {
                let facts = SecondPersonContext {
                    other_eligible_holders,
                    ..pay
                };
                (company, facts)
            })
            .collect();
        holders.pay = pay;
    }
    Ok(holders)
}

/// The facts for an act whose second person must hold every one of `features`, and who they are.
async fn second_person_holding(
    hr: &HrService,
    principal: &Principal,
    policy: Option<SettingKey>,
    features: &'static [Feature],
) -> Result<(SecondPersonContext, Vec<Uuid>), HrApiError> {
    let org = principal.org_id;
    let requester = principal.user_id;
    let facts = with_org_conn::<_, _, HrError>(hr.pool(), org, move |tx| {
        Box::pin(async move {
            let now = OffsetDateTime::now_utc();
            let keys = [
                SettingKey::AuthzSecondPersonMinGrantAge,
                SettingKey::AuthzSoleHolderMode,
            ];
            let settings = resolve_in_tx(tx.as_mut(), org, &keys, None, now).await?;
            let min_grant_age_days = match setting(&settings, keys[0])? {
                SettingValue::Int(days) => i32::try_from(days).map_err(|_| {
                    KernelError::internal("authz.second_person.min_grant_age is out of range")
                })?,
                _ => {
                    return Err(KernelError::internal(
                        "authz.second_person.min_grant_age is not an integer",
                    )
                    .into());
                }
            };
            // Fail closed: anything but the documented loosening reads as refuse.
            let sole_holder_refuse = !matches!(
                setting(&settings, keys[1])?,
                SettingValue::Code("step_up_notice_review")
            );
            let queries: Vec<SecondPersonQuery> = features
                .iter()
                .map(|feature| SecondPersonQuery {
                    org,
                    feature: *feature,
                    // A correction is an org-wide HR act: all-scope holders only.
                    branch: None,
                    requester,
                    excluded: Vec::new(),
                    case_created_at: now,
                    min_grant_age_days,
                })
                .collect();
            let others = second_person_facts_in_tx(tx, &queries, None)
                .await?
                .into_iter()
                .map(|fact| fact.eligible)
                .reduce(|all, holders| &all & &holders)
                .unwrap_or_default();
            // The route as configured: this read commits before the write, so the write decides
            // setup itself under its own phase lock (`in_setup`) and never trusts a stale phase.
            let routed = match policy {
                Some(key) => approval_route_configured_in_tx(tx.as_mut(), org, key).await?,
                None => true,
            };
            let context = SecondPersonContext {
                other_eligible_holders: u64::try_from(others.len()).unwrap_or(0),
                sole_holder_refuse,
                routed,
            };
            Ok((context, others.into_iter().collect()))
        })
    })
    .await?;
    Ok(facts)
}
