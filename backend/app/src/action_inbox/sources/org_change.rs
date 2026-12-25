// SPDX-License-Identifier: LicenseRef-Proprietary
//! Org-change work uses the same feature floors, policy and person SoD as its record.

use crate::error::AppError;
use console_action_inbox_application::decision::DecisionPolicy;
use console_action_inbox_application::{
    ActionInboxLink, ActionInboxSourceItem, ActionInboxSourcePage, ActionInboxSourceQuery,
};
use console_kernel_core::KernelError;
use console_platform_authz::{
    Action, Feature, PermissionLevel, Principal, authorize_capability, permission_for,
};
use console_platform_db::with_org_conn;
use sqlx::PgPool;
use std::collections::HashMap;
use time::{Date, OffsetDateTime, PrimitiveDateTime, Time, macros::offset};
use uuid::Uuid;

#[derive(sqlx::FromRow)]
struct Change {
    id: Uuid,
    code: String,
    target_label: String,
    effective_date: Date,
    kind: String,
    waiting_role: Option<String>,
    created_at: OffsetDateTime,
    drafted_by: Uuid,
    drafted_by_name: Option<String>,
    command_id: Option<Uuid>,
    /// The recorded code of what kept a due change from applying, empty where none was recorded.
    refusal: Option<String>,
}

// Keep membership identical for the exact count and keyset page. A caller confined to
// its grants meets only the requests the change list shows it ($10) and applies only
// those whose every node it may apply ($11); approval rows are admitted by the step
// authority instead.
macro_rules! eligible {
    () => {
        "WITH classified AS (SELECT r.id, r.code, r.target_label, r.effective_date, r.created_at, r.drafted_by, \
         ((r.effective_date + 1)::timestamp AT TIME ZONE 'Asia/Seoul') - interval '1 microsecond' AS inbox_due, \
         (SELECT u.display_name FROM person_accounts_current u WHERE u.org_id = r.org_id AND u.id = r.drafted_by) AS drafted_by_name, \
         (SELECT e.command_id FROM ordinary_audit_events e WHERE e.org_id = r.org_id \
          AND e.target_type = 'org_change_request' AND e.target_id = r.id::text \
          AND e.outcome = 'ALLOWED' AND e.command_id IS NOT NULL \
          ORDER BY e.created_at DESC, e.id DESC LIMIT 1) AS command_id, \
         CASE WHEN r.status = 'APPROVED' THEN \
          (SELECT CASE WHEN e.action = 'effectuate.refused' THEN COALESCE(e.reason_code, '') END \
             FROM org_change_events e WHERE e.org_id = r.org_id AND e.request_id = r.id \
              AND e.action IN ('effectuate.refused', 'reschedule') \
            ORDER BY e.created_at DESC, e.id DESC LIMIT 1) END AS refusal, \
         (SELECT s.role_key FROM org_change_approval_steps s \
          WHERE s.org_id = r.org_id AND s.request_id = r.id AND s.decision = 'PENDING' \
            AND s.round = (SELECT COALESCE(MAX(m.round), 1) FROM org_change_approval_steps m \
                           WHERE m.org_id = r.org_id AND m.request_id = r.id) \
          ORDER BY s.step_order LIMIT 1) AS waiting_role, \
         CASE \
          WHEN r.drafted_by = $2 AND r.status IN ('DRAFT','PRECHECKED','RETURNED') AND $5 \
           THEN 'org_change_draft' \
          WHEN r.drafted_by = $2 AND r.status = 'REJECTED' AND $5 \
           AND NOT EXISTS (SELECT 1 FROM org_change_requests n WHERE n.org_id = r.org_id AND n.supersedes_id = r.id) \
           THEN 'org_change_rejected' \
          WHEN r.drafted_by = $2 AND r.status = 'SETTLING' AND $7 THEN 'org_change_settle' \
          WHEN r.status = 'APPROVED' AND (r.drafted_by = $2 OR ($8 AND ($11::uuid[] IS NULL OR r.id = ANY($11)))) AND r.effective_date > $4 \
           THEN 'org_change_scheduled' \
          WHEN r.status = 'APPROVED' AND (r.drafted_by = $2 OR ($8 AND ($11::uuid[] IS NULL OR r.id = ANY($11)))) AND r.effective_date <= $4 AND $7 \
           THEN 'org_change_apply' \
          WHEN r.drafted_by = $2 AND r.status IN ('IN_APPROVAL','APPROVED') THEN 'org_change_waiting' \
          WHEN r.status = 'IN_APPROVAL' AND r.id = ANY($6::uuid[]) \
           AND EXISTS (SELECT 1 FROM org_change_approval_steps s WHERE s.org_id = r.org_id \
            AND s.request_id = r.id AND s.decision = 'PENDING' \
            AND s.round = (SELECT COALESCE(MAX(m.round), 1) FROM org_change_approval_steps m \
                           WHERE m.org_id = r.org_id AND m.request_id = r.id)) THEN 'org_change_approve' \
         END AS kind \
         FROM org_change_requests r WHERE r.org_id = $1 AND r.created_at <= $3), \
         eligible AS (SELECT * FROM classified WHERE kind IS NOT NULL \
         AND (kind = 'org_change_approve' OR $10::uuid[] IS NULL OR id = ANY($10)) \
         AND ($9 = 'all' OR ($9 = 'turn' AND kind NOT IN ('org_change_waiting','org_change_scheduled')) \
           OR ($9 = 'waiting' AND kind = 'org_change_waiting') \
           OR ($9 = 'scheduled' AND kind = 'org_change_scheduled') OR $9 = 'deadlines')) "
    };
}

// Match orgchange-rest's feature floor, including its legacy matrix fallback.
pub(crate) fn holds(principal: &Principal, feature: Feature) -> bool {
    principal
        .roles
        .iter()
        .any(|role| permission_for(*role, feature) == PermissionLevel::Allow)
        || authorize_capability(principal, Action::new(feature)).is_ok()
        || (feature == Feature::OrgChangeApprove
            && console_orgchange_rest::scoped_approver(principal))
}

pub(crate) async fn page(
    pool: &PgPool,
    principal: &Principal,
    query: ActionInboxSourceQuery,
    policy: Option<DecisionPolicy>,
    authorization: &console_platform_request_context::Authorization,
) -> Result<ActionInboxSourcePage, KernelError> {
    let reader = holds(principal, Feature::OrgChangeRead);
    if !reader && !console_orgchange_rest::scoped_approver(principal) {
        return Ok(super::super::empty_source_page());
    }
    let principal = principal.clone();
    let authorization = authorization.clone();
    let org = principal.org_id;
    // A branchless reviewer receives only the pending IDs admitted below.
    // A NULL requester cannot match any draft, waiting or scheduled row.
    let me = *principal.user_id.as_uuid();
    let requester = reader.then_some(me);
    let confined = console_orgchange_rest::confined(&principal);
    let draft = reader && holds(&principal, Feature::OrgChangeDraft);
    let apply_others = reader && holds(&principal, Feature::OrgChangeApply);
    let filter = match query.filter {
        console_action_inbox_application::InboxFilter::Turn => "turn",
        console_action_inbox_application::InboxFilter::Waiting => "waiting",
        console_action_inbox_application::InboxFilter::Scheduled => "scheduled",
        console_action_inbox_application::InboxFilter::Deadlines => "deadlines",
        _ => "all",
    };
    let (rows, total, decisions, conceal) = with_org_conn::<_, _, AppError>(pool, org, move |tx| {
        Box::pin(async move {
            let access = authorization.get_in(tx, org, *principal.user_id.as_uuid()).await.map_err(|e| AppError::Internal(e.to_string()))?;
            let facts: HashMap<_, _> = console_orgchange_adapter_postgres::step_decision_facts_with_access_in_tx(
                tx, org, principal.user_id, console_orgchange_adapter_postgres::StepDecisionScope::OpenQueue,
                &access,
            ).await.map_err(|e| AppError::Internal(e.to_string()))?
                .into_iter().map(|row| (row.id, row)).collect();
            let approve: Vec<Uuid> = facts.iter().filter_map(|(id, row)| {
                    console_platform_authz::cedar_pbac::actions::approval_document_list::decide(
                        &principal.user_id.to_string(), &org.to_string(), &org.to_string(), row.approval_list_facts(), "pending",
                    ).unwrap_or(false).then_some(*id)
                }).collect();
            let (readable, applicable) = if confined {
                let scope = console_orgchange_adapter_postgres::inbox_scope_in_tx(tx, org, principal.user_id, &access)
                    .await.map_err(|e| AppError::Internal(e.to_string()))?;
                (scope.readable, Some(scope.applicable))
            } else {
                (None, None)
            };
            let apply = apply_others || (draft && policy.is_none_or(|policy| !policy.routed));
            let today = query.now.to_offset(offset!(+9)).date();
            let count: i64 =
                sqlx::query_scalar(concat!(eligible!(), "SELECT count(*) FROM eligible"))
                    .bind(org.as_uuid())
                    .bind(requester)
                    .bind(query.as_of)
                    .bind(today)
                    .bind(draft)
                    .bind(&approve)
                    .bind(apply)
                    .bind(apply_others)
                    .bind(filter)
                    .bind(&readable)
                    .bind(&applicable)
                    .fetch_one(tx.as_mut())
                    .await?;
            let mut rows = sqlx::query_as::<_, Change>(concat!(
                eligible!(),
                "SELECT * FROM eligible WHERE ($13::text IS NULL \
                 OR inbox_due > $12 OR (inbox_due = $12 AND (created_at, ('org_change:' || id::text)) > ($14, $13))) \
                 ORDER BY inbox_due ASC NULLS LAST, created_at, id LIMIT $15"
            ))
            .bind(org.as_uuid())
            .bind(requester)
            .bind(query.as_of)
            .bind(today)
            .bind(draft)
            .bind(&approve)
            .bind(apply)
            .bind(apply_others)
            .bind(filter)
            .bind(&readable)
            .bind(&applicable)
            .bind(query.after.as_ref().and_then(|p| p.due))
            .bind(query.after.as_ref().map(|p| p.id.clone()))
            .bind(query.after.as_ref().map(|p| p.created_at))
            .bind(i64::try_from(query.limit.saturating_add(1)).unwrap_or(i64::MAX))
            .fetch_all(tx.as_mut())
            .await?;
            for row in &mut rows {
                if row.kind == "org_change_approve" && !facts.get(&row.id).is_some_and(|f| f.tenant_read) {
                    row.drafted_by_name = None;
                }
            }
            let ids = rows.iter().take(query.limit)
                .filter(|row| matches!(row.kind.as_str(), "org_change_approve" | "org_change_waiting"))
                .map(|row| row.id).collect();
            let decisions = super::super::decisions::load(tx, &principal, ids, facts.into_iter().map(|(id, row)| (id, row.decision)).collect(), policy, &access).await?;
            Ok((rows, count, decisions, readable.is_some()))
        })
    })
    .await
    .map_err(|error| super::super::source_failure("org_change", error))?;
    let has_more = rows.len() > query.limit;
    Ok(ActionInboxSourcePage {
        items: rows
            .into_iter()
            .take(query.limit)
            .map(|row| {
                // Who drafted another's change is for readers of the whole tenant.
                let drafter = if conceal && row.drafted_by != me { None } else { row.drafted_by_name };
                let mut context = serde_json::json!({"command": match row.kind.as_str() { "org_change_approve" => Some("approve"), "org_change_apply" => Some("effectuate"), _ => None }, "drafter": drafter.unwrap_or_default(), "command_id": row.command_id });
                if let Some(code) = &row.refusal {
                    context["refused"] = serde_json::json!({ "reason_code": (!code.is_empty()).then_some(code) });
                }
                if let Some(fields) = decisions.get(&row.id) {
                    context["decision"] = fields.clone();
                }
                ActionInboxSourceItem {
                    due_basis: None,
                    context: Some(context),
                    id: format!("org_change:{}", row.id),
                    kind: row.kind,
                    ref_code: row.code,
                    title: row.target_label,
                    site: None,
                    who: row.waiting_role,
                    due: Some(
                        PrimitiveDateTime::new(row.effective_date, Time::MAX - time::Duration::nanoseconds(999))
                            .assume_offset(offset!(+9)),
                    ),
                    submitted: None,
                    links: vec![ActionInboxLink {
                        kind: "org_change".into(),
                        id: row.id.to_string(),
                        label: None,
                    }],
                    created_at: row.created_at,
                }

            })
            .collect(),
        total: usize::try_from(total).unwrap_or(0),
        total_is_exact: true,
        has_more,
    })
}

#[cfg(test)]
#[path = "org_change_tests.rs"]
mod tests;
