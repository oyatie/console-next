// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[derive(Deserialize)]
pub(super) struct OptionQuery {
    kind: OptionKind,
    branch_id: Option<uuid::Uuid>,
    q: Option<String>,
    offset: Option<u32>,
}
#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum OptionKind {
    Branch,
    Asset,
    Mechanic,
    Approver,
    PlanOrder,
}
#[derive(Serialize)]
pub(super) struct OptionRow {
    id: uuid::Uuid,
    branch_id: uuid::Uuid,
    label: String,
    management_no: Option<String>,
}
pub(super) async fn options(
    State(state): State<WorkOrderRestState>,
    headers: HeaderMap,
    Query(q): Query<OptionQuery>,
) -> Result<Json<Vec<OptionRow>>, RestError> {
    use Feature::*;
    let p = principal_from_headers(&state, &headers).await?;
    let features: &[Feature] = match q.kind {
        OptionKind::Branch => &[WorkOrderCreate, DailyPlanRequest],
        OptionKind::Asset => &[WorkOrderCreate],
        OptionKind::Mechanic => &[AssigneeManage, DailyPlanRequest, DailyPlanReview],
        OptionKind::Approver => &[AssigneeManage],
        OptionKind::PlanOrder => &[DailyPlanRequest, DailyPlanReview],
    };
    let scope = console_platform_authz::visible_feature_scope(&p, features)
        .map_err(RestError::from_kernel)?;
    let branches = match scope {
        BranchScope::All => None,
        BranchScope::Branches(v) => Some(v.into_iter().map(|b| *b.as_uuid()).collect::<Vec<_>>()),
    };
    let search = q.q.unwrap_or_default();
    if search.chars().count() > 160 {
        return Err(RestError::bad_request("search exceeds 160 characters"));
    }
    let branch = q.branch_id;
    if !matches!(q.kind, OptionKind::Branch) && branch.is_none() {
        return Err(RestError::bad_request("select a branch"));
    }
    let mine = matches!(q.kind, OptionKind::Mechanic)
        && branch.is_some_and(|b| {
            [AssigneeManage, DailyPlanReview]
                .iter()
                .all(|f| authorize(&p, Action::new(*f), BranchId::from_uuid(b)).is_err())
        });
    let assigned = matches!(q.kind, OptionKind::PlanOrder)
        && branch.is_some_and(|b| {
            [WorkOrderReadAll, DailyPlanReview]
                .iter()
                .all(|f| authorize(&p, Action::new(*f), BranchId::from_uuid(b)).is_err())
        });
    let inner = match q.kind {
        OptionKind::Branch => {
            "SELECT id, id AS branch_id, name AS label, NULL::text AS management_no FROM branches WHERE deactivated_at IS NULL"
        }
        OptionKind::Asset => {
            "SELECT id, branch_id, concat_ws(' · ',management_no,equipment_no,model) AS label, management_no FROM registry_equipment WHERE management_no IS NOT NULL"
        }
        OptionKind::Mechanic | OptionKind::Approver => {
            "SELECT u.id, $2::uuid AS branch_id, u.display_name AS label, NULL::text AS management_no FROM person_accounts_current u WHERE u.is_active AND (u.roles && ARRAY['EXECUTIVE','SUPER_ADMIN']::text[] OR EXISTS(SELECT 1 FROM user_branches b WHERE b.org_id=u.org_id AND b.user_id=u.id AND b.branch_id=$2))"
        }
        OptionKind::PlanOrder => {
            "SELECT w.id,w.branch_id,concat_ws(' · ',w.request_no,e.equipment_no,w.symptom) AS label,NULL::text AS management_no FROM work_orders w JOIN registry_equipment e ON e.id=w.equipment_id AND e.org_id=w.org_id"
        }
    };
    // Only the closed OptionKind selects SQL fragments. All caller input is bound.
    let sql = sqlx::AssertSqlSafe(format!(
        "SELECT id,branch_id,label,management_no FROM ({inner}) o WHERE ($1::uuid[] IS NULL OR branch_id=ANY($1)) AND ($2::uuid IS NULL OR branch_id=$2) AND strpos(lower(label),lower($3))>0 AND ($4::uuid IS NULL OR id=$4) AND ($6::uuid IS NULL OR EXISTS(SELECT 1 FROM work_order_assignments a WHERE a.work_order_id=o.id AND a.mechanic_id=$6)) ORDER BY label,id LIMIT 26 OFFSET $5"
    ));
    let own = mine.then_some(*p.user_id.as_uuid());
    let rows = with_org_conn::<_, _, RestError>(state.store.pool(), p.org_id, move |tx| {
        Box::pin(async move {
            let rows = sqlx::query(sql)
                .bind(branches)
                .bind(branch)
                .bind(search)
                .bind(own)
                .bind(i64::from(q.offset.unwrap_or_default()))
                .bind(assigned.then_some(*p.user_id.as_uuid()))
                .fetch_all(tx.as_mut())
                .await?;
            rows.into_iter()
                .map(|r| {
                    Ok(OptionRow {
                        id: r.try_get("id")?,
                        branch_id: r.try_get("branch_id")?,
                        label: r.try_get("label")?,
                        management_no: r.try_get("management_no")?,
                    })
                })
                .collect()
        })
    })
    .await?;
    Ok(Json(rows))
}
pub(super) fn allow_plan(
    p: &Principal,
    plan: &console_workorder_application::DailyPlanSummary,
) -> Result<(), RestError> {
    if [Feature::DailyPlanReview, Feature::OrgWideQueueTriage]
        .iter()
        .any(|f| authorize(p, Action::new(*f), plan.branch_id).is_ok())
        || (p.user_id == plan.mechanic_id
            && authorize(p, Action::new(Feature::DailyPlanRequest), plan.branch_id).is_ok())
    {
        return Ok(());
    }
    Err(RestError::from_kernel(KernelError::not_found(
        "daily plan was not found",
    )))
}

#[derive(Serialize)]
pub(super) struct Links {
    targets: Vec<Target>,
    outsourcing: Vec<Vendor>,
}
#[derive(Serialize)]
struct Target {
    id: uuid::Uuid,
    reason: String,
    status: String,
    #[serde(with = "time::serde::rfc3339")]
    due_at: time::OffsetDateTime,
    review_memo: Option<String>,
}
#[derive(Serialize)]
struct Vendor {
    id: uuid::Uuid,
    vendor: String,
    reason: String,
    status: String,
}
#[derive(Deserialize, Default)]
pub(super) struct RelatedPage {
    #[serde(default)]
    offset: u32,
}
pub(super) async fn related(
    State(state): State<WorkOrderRestState>,
    headers: HeaderMap,
    Path(id): Path<uuid::Uuid>,
    Query(page): Query<RelatedPage>,
) -> Result<Json<Links>, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    order_visibility::OrderVisibility::new(&principal)?
        .require_order(state.store.pool(), WorkOrderId::from_uuid(id))
        .await?;
    let records=with_org_conn::<_,_,RestError>(state.store.pool(),principal.org_id,move |tx|Box::pin(async move {
        let offset=i64::from(page.offset);
        let targets=sqlx::query_as::<_,(uuid::Uuid,String,String,time::OffsetDateTime,Option<String>)>(
            "SELECT id,reason,status,requested_target_due_at,review_memo FROM target_change_requests
             WHERE work_order_id=$1 ORDER BY (status='REQUESTED') DESC,created_at DESC,id LIMIT 26 OFFSET $2")
            .bind(id).bind(offset).fetch_all(tx.as_mut()).await?
            .into_iter().map(|(id,reason,status,due_at,review_memo)|Target{id,reason,status,due_at,review_memo}).collect();
        let outsourcing=sqlx::query_as::<_,(uuid::Uuid,String,String,String)>(
            "SELECT o.id,v.name,o.reason,o.status FROM outsource_works o
             JOIN outsource_vendors v ON v.id=o.vendor_id AND v.org_id=o.org_id
             WHERE o.work_order_id=$1 ORDER BY o.requested_at DESC,o.id LIMIT 26 OFFSET $2")
            .bind(id).bind(offset).fetch_all(tx.as_mut()).await?
            .into_iter().map(|(id,vendor,reason,status)|Vendor{id,vendor,reason,status}).collect();
        Ok(Links{targets,outsourcing})
    })).await?;
    Ok(Json(records))
}
