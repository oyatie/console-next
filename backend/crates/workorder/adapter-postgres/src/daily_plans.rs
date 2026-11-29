// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
impl PgWorkOrderStore {
    pub async fn create_daily_plan(
        &self,
        command: CreateDailyPlanCommand,
    ) -> Result<DailyPlanSummary, PgWorkOrderError> {
        self.create_scoped_daily_plan(command, false).await
    }

    pub async fn create_scoped_daily_plan(
        &self,
        command: CreateDailyPlanCommand,
        require_assignment: bool,
    ) -> Result<DailyPlanSummary, PgWorkOrderError> {
        let org = current_org().map_err(KernelError::from)?;
        let org_uuid = *org.as_uuid();
        let plan_id = DailyPlanId::new();
        let branch_id = command.branch_id;
        let actor = command.actor;
        let mechanic_id = command.mechanic_id;
        let plan_date = command.plan_date;
        let items = command.items;
        let occurred_at = command.occurred_at;
        let event = daily_plan_audit_event(
            "daily_plan.create",
            actor,
            org,
            branch_id,
            plan_id,
            command.trace,
            occurred_at,
        )?;

        with_audit::<_, DailyPlanSummary, PgWorkOrderError>(&self.pool, event, |tx| {
            Box::pin(async move {
                let mechanic_name=sqlx::query_scalar::<_,String>("SELECT u.display_name FROM person_accounts_current u WHERE u.id=$1 AND u.is_active AND (u.roles && ARRAY['EXECUTIVE','SUPER_ADMIN']::text[] OR EXISTS(SELECT 1 FROM user_branches b WHERE b.user_id=u.id AND b.org_id=u.org_id AND b.branch_id=$2))")
                .bind(*mechanic_id.as_uuid()).bind(*branch_id.as_uuid()).fetch_optional(tx.as_mut()).await?
                .ok_or_else(||KernelError::not_found("active branch mechanic was not found"))?;
                if items.is_empty() {
                    return Err(KernelError::validation(
                        "daily plan must include at least one item",
                    )
                    .into());
                }
                sqlx::query(
                    r#"
                    INSERT INTO daily_work_plans (
                        id, branch_id, mechanic_id, plan_date, status, created_at, updated_at, org_id
                    )
                    VALUES ($1, $2, $3, $4, 'DRAFT', $5, $5, $6)
                    "#,
                )
                .bind(*plan_id.as_uuid())
                .bind(*branch_id.as_uuid())
                .bind(*mechanic_id.as_uuid())
                .bind(plan_date)
                .bind(occurred_at)
                .bind(org_uuid)
                .execute(tx.as_mut())
                .await?;

                for (index, item) in items.into_iter().enumerate() {
                    let sort_order = i32::try_from(index + 1)
                        .map_err(|_| KernelError::validation("daily plan item index overflow"))?;
                    if item.description.trim().is_empty() {
                        return Err(KernelError::validation(
                            "daily plan item description is required",
                        )
                        .into());
                    }
                    let work_order_branch: Option<uuid::Uuid> = sqlx::query_scalar(
                        r#"
                        SELECT branch_id
                        FROM work_orders
                        WHERE id = $1 AND org_id = $2 AND (NOT $3 OR EXISTS(
                          SELECT 1 FROM work_order_assignments a WHERE a.work_order_id=work_orders.id AND a.mechanic_id=$4))
                        "#,
                    )
                    .bind(*item.work_order_id.as_uuid())
                    .bind(org_uuid).bind(require_assignment).bind(*actor.as_uuid())
                    .fetch_optional(tx.as_mut())
                    .await?;
                    match work_order_branch {
                        Some(found_branch) if found_branch == *branch_id.as_uuid() => {}
                        Some(_) => {
                            return Err(KernelError::validation(
                                "daily plan work order must belong to the selected branch",
                            )
                            .into());
                        }
                        None => {
                            return Err(KernelError::not_found(
                                "daily plan source work order was not found",
                            )
                            .into());
                        }
                    }
                    let description = item.description.trim().to_owned();
                    sqlx::query(
                        r#"
                        INSERT INTO daily_work_plan_items (
                            plan_id, work_order_id, description, sort_order, org_id
                        )
                        VALUES ($1, $2, $3, $4, $5)
                        "#,
                    )
                    .bind(*plan_id.as_uuid())
                    .bind(*item.work_order_id.as_uuid())
                    .bind(&description)
                    .bind(sort_order)
                    .bind(org_uuid)
                    .execute(tx.as_mut())
                    .await?;
                }
                let stored_items = daily_plan_items(tx, plan_id).await?;

                Ok(DailyPlanSummary {
                    id: plan_id,
                    branch_id,
                    mechanic_id,
                    plan_date,
                    mechanic_name:Some(mechanic_name),
                    status: DailyPlanStatus::Draft,
                    items: stored_items,
                })
            })
        })
        .await
    }

    /// The approval-queue list of daily work plans (#19.17). Branch-scoped to the
    /// caller and armed via `with_org_conn(current_org())`, so it surfaces only
    /// the tenant's plans as `console_rt`. Carries NO status filter — DRAFT/REQUESTED
    /// plans MUST appear to the approver — and is ordered newest-plan-first.
    pub async fn list_daily_plans(
        &self,
        query: DailyPlanListQuery,
    ) -> Result<DailyPlanListPage, PgWorkOrderError> {
        self.list_daily_plans_window(query, 0, None, None).await
    }

    pub async fn list_daily_plans_window(
        &self,
        query: DailyPlanListQuery,
        offset: u32,
        limit: Option<u16>,
        visibility: Option<(UserId, BranchScope)>,
    ) -> Result<DailyPlanListPage, PgWorkOrderError> {
        let org = current_org().map_err(KernelError::from)?;
        let items = with_org_conn::<_, _, PgWorkOrderError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let mut builder = QueryBuilder::<Postgres>::new(
                    r#"
                    SELECT id, branch_id, mechanic_id, plan_date, status, (SELECT u.display_name FROM person_accounts_current u WHERE u.id=daily_work_plans.mechanic_id AND u.org_id=daily_work_plans.org_id) AS mechanic_name
                    FROM daily_work_plans
                    WHERE
                    "#,
                );
                match &query.branch_scope {
                    BranchScope::All => {
                        builder.push("TRUE");
                    }
                    BranchScope::Branches(branches) if branches.is_empty() => {
                        builder.push("FALSE");
                    }
                    BranchScope::Branches(branches) => {
                        let ids = branches.iter().map(|b| *b.as_uuid()).collect::<Vec<_>>();
                        builder.push("branch_id = ANY(");
                        builder.push_bind(ids);
                        builder.push(")");
                    }
                }
                if let Some(plan_date) = query.plan_date {
                    builder.push(" AND plan_date = ");
                    builder.push_bind(plan_date);
                }
                if let Some((actor, BranchScope::Branches(branches))) = visibility {
                    builder.push(" AND (mechanic_id=").push_bind(*actor.as_uuid()).push(" OR branch_id=ANY(").push_bind(branches.into_iter().map(|b|*b.as_uuid()).collect::<Vec<_>>()).push("))");
                }
                builder.push(" ORDER BY plan_date DESC, created_at DESC, id DESC");
                if let Some(limit)=limit {builder.push(" LIMIT ").push_bind(i64::from(limit));}
                else if query.plan_date.is_none() {builder.push(" LIMIT 200");}
                if offset > 0 {builder.push(" OFFSET ").push_bind(i64::from(offset));}
                let rows = builder.build().fetch_all(tx.as_mut()).await?;
                let mut plans = Vec::with_capacity(rows.len());
                for row in rows {
                    let mut plan = daily_plan_summary_from_row(&row)?;
                    plan.items = daily_plan_items(tx, plan.id).await?;
                    plans.push(plan);
                }
                Ok(plans)
            })
        })
        .await?;
        Ok(DailyPlanListPage { items })
    }
}
