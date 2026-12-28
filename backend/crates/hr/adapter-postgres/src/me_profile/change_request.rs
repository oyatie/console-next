// SPDX-License-Identifier: LicenseRef-Proprietary
use http::StatusCode;
use serde_json::{Value, json};
use time::OffsetDateTime;

use console_hr_domain::requests::ChangeRequestKind;
use console_kernel_core::{AuditAction, AuditEvent, TraceContext};
use console_platform_authz::Principal;
use console_platform_db::with_audits;

use super::{CreateSelfChangeRequest, SelfChangeRequestField};
use crate::certificates::self_service::require_self_employee;
use crate::requests::ChangeRequestResponse;
use crate::requests::create::{NewChangeRequest, insert_change_request_in_tx};
use crate::rrn::govern::refused;
use crate::{HrError, HrService, register_facts};

impl HrService {
    pub async fn create_me_profile_change_request(
        &self,
        principal: Principal,
        body: CreateSelfChangeRequest,
    ) -> Result<ChangeRequestResponse, HrError> {
        if principal.support.is_some() {
            return Err(refused(
                StatusCode::FORBIDDEN,
                "support_session_read_only",
                "support sessions cannot file profile change requests",
            ));
        }
        let field_name = body.field.as_str();
        let normalized_change_value = match body.field {
            SelfChangeRequestField::Address => {
                if body.bank_account_registered.is_some() {
                    return Err(HrError::validation(
                        "bank_account_registered must not be sent for an address request",
                    ));
                }
                let raw = body
                    .address
                    .as_ref()
                    .filter(|v| !v.is_null())
                    .ok_or_else(|| HrError::validation("address is required"))?;
                let normalized = register_facts::normalize("address", raw)?
                    .ok_or_else(|| HrError::validation("address is required"))?;
                serde_json::from_str::<Value>(&normalized)
                    .map_err(|_| HrError::validation("address must be a valid address object"))?
            }
            // The sealed salary account is the one record of an account on file: the employee
            // enters or confirms it through the profile write, and the flag follows it.
            SelfChangeRequestField::BankAccountRegistered => {
                return Err(HrError::from_kernel(
                    console_kernel_core::KernelError::validation(
                        "enter or confirm the salary account itself; the flag follows it",
                    )
                    .with_code("bank_account_registered_retired"),
                ));
            }
        };
        let note = body
            .note
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| {
                if s.chars().count() > 500 || s.chars().any(char::is_control) {
                    Err(HrError::validation(
                        "note must be 500 characters or fewer without control characters",
                    ))
                } else {
                    Ok(s.to_owned())
                }
            })
            .transpose()?;

        let payload = json!({ "changes": { field_name: normalized_change_value } });
        let org = principal.org_id;
        let org_uuid = *org.as_uuid();
        let user_uuid = *principal.user_id.as_uuid();

        with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let (_, employee_id) = require_self_employee(tx, &principal).await?;
                let duplicate: bool = sqlx::query_scalar(
                    "SELECT EXISTS ( \
                         SELECT 1 FROM change_requests \
                         WHERE org_id = $1 AND kind = 'PROFILE_CORRECTION' \
                           AND subject_type = 'EMPLOYEE' AND subject_id = $2 \
                           AND status = 'OPEN' AND (payload->'changes') ? $3 \
                     )",
                )
                .bind(org_uuid)
                .bind(employee_id)
                .bind(field_name)
                .fetch_one(tx.as_mut())
                .await?;
                if duplicate {
                    return Err(refused(
                        StatusCode::CONFLICT,
                        "change_request_already_open",
                        "an open change request for this field is already pending review",
                    ));
                }
                let created = insert_change_request_in_tx(
                    tx,
                    NewChangeRequest {
                        org: org_uuid,
                        kind: ChangeRequestKind::ProfileCorrection,
                        subject_type: "EMPLOYEE",
                        subject_id: employee_id,
                        payload: &payload,
                        reason_code: "SELF_SERVICE",
                        note: note.as_deref(),
                        requested_by: user_uuid,
                        assignee_user_id: None,
                    },
                )
                .await?;
                let event = AuditEvent::new(
                    Some(principal.user_id),
                    AuditAction::new("change_request.create").map_err(HrError::from_kernel)?,
                    "change_request",
                    created.id.to_string(),
                    TraceContext::generate(),
                    OffsetDateTime::now_utc(),
                )
                .with_org(org)
                .with_snapshots(
                    None,
                    Some(json!({
                        "self_read": true,
                        "kind": "PROFILE_CORRECTION",
                        "subject_id": employee_id,
                        "field": field_name,
                    })),
                );
                Ok((created, vec![event]))
            })
        })
        .await
    }
}
