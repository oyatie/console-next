// SPDX-License-Identifier: LicenseRef-Proprietary
//! Postgres persistence for per-employee custom roster field values (`GET/PUT /api/v1/employees/{id}/roster-fields`).

use std::collections::{BTreeMap, BTreeSet};

use console_kernel_core::{AuditAction, AuditEvent, KernelError, OrgId, TraceContext, UserId};
use console_platform_authz::{Feature, Principal};
use console_platform_db::with_audits;
use serde_json::json;
use sqlx::types::Json;
use sqlx::{Postgres, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::rules::RosterFieldChoice;
use super::values_rules::{
    EmployeeRosterFieldValue, EmployeeRosterFieldValuesResponse, PutEmployeeRosterFieldsRequest,
    invalid_value, validate_value,
};
use super::view;
use crate::authz::{authorize_hr_person, hr_may_person, hr_reach};
use crate::directory::access_log::{DirectoryAccess, access_event, actor_employee_id};
use crate::lifecycle::title_reason::coded;
use crate::{HrError, HrService};

async fn load_employee_values_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee_id: Uuid,
) -> Result<Vec<EmployeeRosterFieldValue>, HrError> {
    let rows = sqlx::query(
        "SELECT d.id, d.label, d.value_type, d.section, d.visibility, d.choices, d.active, \
                v.value_text, v.value_choice_id, v.updated_at \
         FROM roster_field_definitions d \
         LEFT JOIN roster_field_values v \
           ON v.org_id = d.org_id AND v.field_id = d.id AND v.employee_id = $2 \
         WHERE d.org_id = $1 AND (d.active OR v.field_id IS NOT NULL) \
         ORDER BY d.active DESC, d.created_at, d.id",
    )
    .bind(org)
    .bind(employee_id)
    .fetch_all(tx.as_mut())
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let def = view(&row)?;
        let value_text: Option<String> = row.try_get("value_text")?;
        let value_choice_id: Option<Uuid> = row.try_get("value_choice_id")?;
        let value_choice_label = value_choice_id.and_then(|cid| {
            def.choices
                .iter()
                .find(|choice| choice.id == cid)
                .map(|choice| choice.label.clone())
        });
        out.push(EmployeeRosterFieldValue {
            field_id: def.id,
            label: def.label,
            value_type: def.value_type,
            section: def.section,
            active: def.active,
            choices: def.choices,
            value_text,
            value_choice_id,
            value_choice_label,
            updated_at: row.try_get("updated_at")?,
        });
    }
    Ok(out)
}

/// Loads displayable custom field values (`field_id -> display_value`) for a page of employees.
pub(crate) async fn load_employee_custom_fields_batch(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee_ids: &[Uuid],
) -> Result<BTreeMap<Uuid, BTreeMap<Uuid, String>>, HrError> {
    if employee_ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let rows = sqlx::query(
        "SELECT v.employee_id, v.field_id, v.value_text, v.value_choice_id, d.choices \
         FROM roster_field_values v \
         JOIN roster_field_definitions d ON d.org_id = v.org_id AND d.id = v.field_id \
         WHERE v.org_id = $1 AND v.employee_id = ANY($2)",
    )
    .bind(org)
    .bind(employee_ids)
    .fetch_all(tx.as_mut())
    .await?;

    let mut by_employee: BTreeMap<Uuid, BTreeMap<Uuid, String>> = BTreeMap::new();
    for row in rows {
        let employee_id: Uuid = row.try_get("employee_id")?;
        let field_id: Uuid = row.try_get("field_id")?;
        let value_text: Option<String> = row.try_get("value_text")?;
        let value_choice_id: Option<Uuid> = row.try_get("value_choice_id")?;
        let Json(choices): Json<Vec<RosterFieldChoice>> = row.try_get("choices")?;
        let display = match (value_text, value_choice_id) {
            (Some(text), _) => Some(text),
            (None, Some(cid)) => choices.into_iter().find(|c| c.id == cid).map(|c| c.label),
            (None, None) => None,
        };
        if let Some(display) = display {
            by_employee
                .entry(employee_id)
                .or_default()
                .insert(field_id, display);
        }
    }
    Ok(by_employee)
}

fn value_audit(
    org: OrgId,
    actor: UserId,
    employee_id: Uuid,
    field_ids: &[Uuid],
) -> Result<AuditEvent, HrError> {
    Ok(AuditEvent::new(
        Some(actor),
        AuditAction::new("roster_field_value.update").map_err(HrError::from_kernel)?,
        "employee",
        employee_id.to_string(),
        TraceContext::generate(),
        OffsetDateTime::now_utc(),
    )
    .with_org(org)
    .with_snapshots(None, Some(json!({ "field_ids": field_ids }))))
}

impl HrService {
    /// Reads per-employee values for all active (and populated retired) custom roster fields.
    pub async fn employee_roster_field_values(
        &self,
        principal: Principal,
        employee_id: Uuid,
    ) -> Result<EmployeeRosterFieldValuesResponse, HrError> {
        hr_reach(&principal, Feature::EmployeeDirectoryRead)?;
        let org = principal.org_id;
        let org_uuid = *org.as_uuid();
        let reader = principal.clone();

        with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                authorize_hr_person(tx, &reader, Feature::EmployeeDirectoryRead, employee_id)
                    .await?;
                let can_edit =
                    hr_may_person(tx, &reader, Feature::EmployeeDirectoryManage, employee_id)
                        .await?;
                let exists: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM employees WHERE org_id = $1 AND id = $2)",
                )
                .bind(org_uuid)
                .bind(employee_id)
                .fetch_one(tx.as_mut())
                .await?;
                if !exists {
                    return Err(HrError::from_kernel(KernelError::not_found(
                        "employee not found",
                    )));
                }
                let items = load_employee_values_tx(tx, org_uuid, employee_id).await?;
                let me = actor_employee_id(tx, &reader).await?;
                let event = access_event(
                    &reader,
                    DirectoryAccess::Detail,
                    &[employee_id],
                    me,
                    json!({ "surface": "roster_fields" }),
                )?;
                Ok((
                    EmployeeRosterFieldValuesResponse {
                        employee_id,
                        items,
                        can_edit,
                    },
                    vec![event],
                ))
            })
        })
        .await
    }

    /// Upserts or clears per-employee custom roster field values with type validation and audit.
    pub async fn put_employee_roster_field_values(
        &self,
        principal: Principal,
        employee_id: Uuid,
        request: PutEmployeeRosterFieldsRequest,
    ) -> Result<EmployeeRosterFieldValuesResponse, HrError> {
        hr_reach(&principal, Feature::EmployeeDirectoryManage)?;
        let (org, actor) = (principal.org_id, principal.user_id);
        let org_uuid = *org.as_uuid();
        let mut seen = BTreeSet::new();
        for entry in &request.values {
            if !seen.insert(entry.field_id) {
                return Err(invalid_value(
                    "roster_field_duplicate",
                    "each field_id may appear at most once",
                ));
            }
        }
        with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                authorize_hr_person(tx, &principal, Feature::EmployeeDirectoryManage, employee_id)
                    .await?;
                let exists: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM employees WHERE org_id = $1 AND id = $2 FOR NO KEY UPDATE)",
                )
                .bind(org_uuid)
                .bind(employee_id)
                .fetch_one(tx.as_mut())
                .await?;
                if !exists {
                    return Err(HrError::from_kernel(KernelError::not_found(
                        "employee not found",
                    )));
                }
                let def_rows = sqlx::query(
                    "SELECT id, label, value_type, section, visibility, choices, active \
                     FROM roster_field_definitions WHERE org_id = $1",
                )
                .bind(org_uuid)
                .fetch_all(tx.as_mut())
                .await?;
                let mut defs = BTreeMap::new();
                for row in &def_rows {
                    let def = view(row)?;
                    defs.insert(def.id, def);
                }
                let mut touched = Vec::with_capacity(request.values.len());
                for entry in &request.values {
                    let def = defs.get(&entry.field_id).ok_or_else(|| {
                        coded(
                            KernelError::not_found("field not found")
                                .with_code("roster_field_not_found"),
                        )
                    })?;
                    let (text, choice_id) = validate_value(def, entry)?;
                    if text.is_none() && choice_id.is_none() {
                        sqlx::query(
                            "DELETE FROM roster_field_values \
                             WHERE org_id = $1 AND employee_id = $2 AND field_id = $3",
                        )
                        .bind(org_uuid)
                        .bind(employee_id)
                        .bind(entry.field_id)
                        .execute(tx.as_mut())
                        .await?;
                    } else {
                        sqlx::query(
                            "INSERT INTO roster_field_values \
                               (org_id, employee_id, field_id, value_text, value_choice_id, updated_by) \
                             VALUES ($1, $2, $3, $4, $5, $6) \
                             ON CONFLICT (org_id, employee_id, field_id) DO UPDATE SET \
                               value_text = EXCLUDED.value_text, \
                               value_choice_id = EXCLUDED.value_choice_id, \
                               updated_by = EXCLUDED.updated_by, \
                               updated_at = now()",
                        )
                        .bind(org_uuid)
                        .bind(employee_id)
                        .bind(entry.field_id)
                        .bind(&text)
                        .bind(choice_id)
                        .bind(actor.as_uuid())
                        .execute(tx.as_mut())
                        .await?;
                    }
                    touched.push(entry.field_id);
                }
                let items = load_employee_values_tx(tx, org_uuid, employee_id).await?;
                let audits = if touched.is_empty() {
                    Vec::new()
                } else {
                    vec![value_audit(org, actor, employee_id, &touched)?]
                };
                Ok((
                    EmployeeRosterFieldValuesResponse {
                        employee_id,
                        items,
                        can_edit: true,
                    },
                    audits,
                ))
            })
        })
        .await
    }
}
