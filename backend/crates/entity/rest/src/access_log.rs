// SPDX-License-Identifier: LicenseRef-Proprietary
//! Entity people have revision/sequence keys, not employee identities. Documents are immutable sets.
use console_entity_application::{
    LegalEntityView, WORKPLACE_PERSONAL_FIELDS, WorkplaceView, workplace_personal_field_is_present,
};
use console_kernel_core::{AuditCommandContext, AuditEvent, AuditOutcome};
use console_platform_authz::Principal;
use console_platform_db::with_audit;
use console_platform_request_context::audit_context::access_log::{
    AccessRecord, access_event_with_subject_refs,
};
use serde_json::json;

use crate::{EntityRestState, error::RestError};

pub(crate) fn subjects(entities: &[LegalEntityView]) -> Vec<String> {
    let mut subjects = Vec::new();
    for entity in entities {
        for state in entity.current.iter().chain(&entity.scheduled) {
            for (table, count) in [
                (
                    "legal_entity_representatives",
                    state.representatives.as_ref().map_or(0, Vec::len),
                ),
                (
                    "legal_entity_directors",
                    state.directors.as_ref().map_or(0, Vec::len),
                ),
            ] {
                for seq in 1..=count {
                    subjects.push(format!("{table}:{}:{}:{seq}", entity.id, state.version));
                }
            }
        }
        for registration in &entity.registrations {
            for state in registration.current.iter().chain(&registration.scheduled) {
                for seq in 1..=state.co_owners.as_ref().map_or(0, Vec::len) {
                    subjects.push(format!(
                        "business_registration_co_owners:{}:{}:{seq}",
                        registration.id, state.version
                    ));
                }
            }
        }
        subjects.extend(workplace_subjects(&entity.workplaces));
    }
    subjects.sort_unstable();
    subjects.dedup();
    subjects
}

pub(crate) fn workplace_subjects(workplaces: &[WorkplaceView]) -> Vec<String> {
    let mut subjects: Vec<_> = workplaces
        .iter()
        .flat_map(|w| {
            // Scheduled revisions are read with the one in force, as the legal entity's are.
            w.current
                .iter()
                .chain(&w.scheduled)
                .filter(|state| {
                    WORKPLACE_PERSONAL_FIELDS
                        .iter()
                        .any(|field| workplace_personal_field_is_present(*field, state))
                })
                .map(|state| format!("workplace_revisions:{}:{}", w.id, state.version))
        })
        .collect();
    subjects.sort_unstable();
    subjects.dedup();
    subjects
}

pub(crate) fn event(
    principal: &Principal,
    action: &'static str,
    target: String,
    subjects: &[String],
) -> Result<AuditEvent, RestError> {
    Ok(access_event_with_subject_refs(
        principal,
        AccessRecord {
            action,
            target_type: if action.starts_with("entity_document.") {
                "entity_document"
            } else if action.starts_with("business_registration.") {
                "business_registration"
            } else if action.starts_with("workplace.") {
                "workplace"
            } else {
                "legal_entity"
            },
            target_id: target,
            subject_ids: &[],
            reader_subject: None,
            details: json!({"subject_id_kind":"immutable_record_reference"}),
        },
        subjects,
    )?)
}

pub(crate) async fn record(s: &EntityRestState, event: AuditEvent) -> Result<(), RestError> {
    with_audit::<_, _, console_platform_db::DbError>(s.store.pool(), event, |_tx| {
        Box::pin(async { Ok(()) })
    })
    .await
    .map_err(console_entity_adapter_postgres::PgEntityError::from)?;
    Ok(())
}

/// A resolved caller's failed read logs no subjects, because none were returned.
pub(crate) async fn refused(
    s: &EntityRestState,
    h: &axum::http::HeaderMap,
    action: &'static str,
    id: uuid::Uuid,
    error: RestError,
) -> RestError {
    let Ok(principal) = crate::auth::principal(s, h).await else {
        return error;
    };
    let result = async {
        let mut access = event(&principal, action, id.to_string(), &[])?;
        access.after.get_or_insert_with(|| json!({}))["refusal_code"] = json!(error.0.code);
        let mut context = AuditCommandContext::for_actor(Some(principal.user_id));
        context.outcome = AuditOutcome::Denied;
        record(s, access.with_command_context(context)).await
    }
    .await;
    result.err().unwrap_or(error)
}

#[cfg(test)]
mod tests {
    use console_entity_application::{ReadStamp, RegularWorkers, WorkplaceState, WorkplaceView};
    use console_entity_domain::codes::OperatingStatus;
    use console_entity_domain::workplace::WithholdingTarget;
    use uuid::Uuid;

    fn state(version: i32, representative: Option<&str>) -> WorkplaceState {
        WorkplaceState {
            version,
            effective_from: time::macros::date!(2026 - 01 - 01),
            before_first_record: false,
            name: "Head office".into(),
            address: None,
            same_address_as_registration: true,
            mail_address: None,
            opened_on: None,
            representative_name: representative.map(Into::into),
            main_product: None,
            phone: None,
            fax: None,
            mobile: None,
            email: None,
            is_construction_site: false,
            is_abstract: false,
            not_registered_reason: None,
            status: OperatingStatus::Continuing,
            status_since: None,
            status_until: None,
            withholding_mode: None,
            bulk_filed_on: None,
            independent_lsa_unit: None,
            independent_lsa_evidence: None,
            change_mode: "DIRECT".into(),
        }
    }

    #[test]
    fn a_scheduled_revisions_personal_fields_are_logged_as_read() {
        let id = Uuid::from_u128(7);
        let workplace = WorkplaceView {
            placement_opens_on: None,
            placement_admits_from: None,
            opened_on_basis: "ENTERED".into(),
            read: ReadStamp {
                as_of: "2026-01-01".into(),
                known_at: None,
                read_only: false,
            },
            id,
            legal_entity_id: Uuid::from_u128(1),
            registration_id: None,
            sub_serial: None,
            not_registered_reason: None,
            is_abstract: false,
            registration_todo: false,
            filing_registration_id: None,
            default_branch_id: None,
            kind_code: None,
            code: None,
            head: None,
            heads: Vec::new(),
            is_primary: true,
            is_head_office: true,
            needs_confirmation: false,
            can_manage: false,
            closed_on: None,
            current: Some(state(1, None)),
            scheduled: vec![state(2, Some("Hong Gildong")), state(3, None)],
            newest_version: 3,
            insurance: Vec::new(),
            insurance_scheduled: Vec::new(),
            insurance_version: 0,
            withholding: WithholdingTarget::SelfUnit { basis: "test" },
            headcount: 0,
            org_unit_id: None,
            regular_workers: RegularWorkers::hold(0),
        };
        assert_eq!(
            super::workplace_subjects(&[workplace]),
            [format!("workplace_revisions:{id}:2")]
        );
    }
}
