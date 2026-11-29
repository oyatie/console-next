// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_inspection_application::{ScheduleOption, ScheduleOptionKind, ScheduleOptions};

impl PgInspectionStore {
    pub async fn schedule_options(
        &self,
        kind: ScheduleOptionKind,
        scope: BranchScope,
        branch: Option<BranchId>,
        search: String,
        offset: i64,
    ) -> Result<ScheduleOptions, PgInspectionError> {
        const PAGE: usize = 25;
        let org = current_org().map_err(KernelError::from)?;
        if offset < 0 || search.chars().count() > 120 {
            return Err(KernelError::validation("invalid inspection option search").into());
        }
        if matches!(kind, ScheduleOptionKind::Mechanic) && branch.is_none() {
            return Err(
                KernelError::validation("a branch is required to select a mechanic").into(),
            );
        }
        let scope = branch.map_or_else(
            || scope.clone(),
            |id| scope.intersect(&BranchScope::single(id)),
        );
        with_org_conn::<_, _, PgInspectionError>(&self.pool, org, move |tx| Box::pin(async move {
            let source = match kind {
                ScheduleOptionKind::Equipment =>
                    "SELECT e.id, e.branch_id, concat_ws(' · ', b.name, s.name, coalesce(nullif(e.management_no,''), e.equipment_no), e.model) AS label
                     FROM registry_equipment e JOIN registry_sites s ON s.id=e.site_id AND s.org_id=e.org_id
                     JOIN branches b ON b.id=e.branch_id AND b.org_id=e.org_id",
                ScheduleOptionKind::Mechanic =>
                    "SELECT u.id, ub.branch_id, u.display_name AS label
                     FROM person_accounts_current u JOIN user_branches ub ON ub.user_id=u.id AND ub.org_id=u.org_id
                     WHERE u.is_active AND u.roles @> ARRAY['MECHANIC']::TEXT[] AND u.team=",
            };
            let mut q = QueryBuilder::<Postgres>::new("SELECT id, branch_id, label FROM (");
            q.push(source);
            if matches!(kind, ScheduleOptionKind::Mechanic) {
                q.push_bind(console_identity_domain::Team::Prevention.as_db_str());
            }
            q.push(") options WHERE ");
            push_branch_column_filter(&mut q, &scope, "branch_id");
            q.push(" AND strpos(lower(label), lower(").push_bind(search.trim()).push(")) > 0 ORDER BY label,id LIMIT ")
                .push_bind(PAGE as i64+1).push(" OFFSET ").push_bind(offset);
            let rows = q.build().fetch_all(tx.as_mut()).await?;
            let next_offset = (rows.len() > PAGE).then(|| offset.saturating_add(PAGE as i64));
            let items = rows.into_iter().take(PAGE).map(|row| Ok(ScheduleOption {
                id: row.try_get("id")?,
                branch_id: BranchId::from_uuid(row.try_get("branch_id")?),
                label: row.try_get("label")?,
            })).collect::<Result<_, sqlx::Error>>()?;
            Ok(ScheduleOptions { items, next_offset })
        })).await
    }
}

pub(super) fn push_branch_column_filter(
    builder: &mut QueryBuilder<Postgres>,
    branch_scope: &BranchScope,
    column: &'static str,
) {
    match branch_scope {
        BranchScope::All => {
            builder.push("TRUE");
        }
        BranchScope::Branches(branches) if branches.is_empty() => {
            builder.push("FALSE");
        }
        BranchScope::Branches(branches) => {
            let branch_ids = branches
                .iter()
                .map(|branch_id| *branch_id.as_uuid())
                .collect::<Vec<_>>();
            builder.push(column);
            builder.push(" = ANY(");
            builder.push_bind(branch_ids);
            builder.push(")");
        }
    };
}

pub(super) async fn ensure_prevention_mechanic_tx(
    tx: &mut Transaction<'_, Postgres>,
    mechanic_id: UserId,
    branch_id: BranchId,
) -> Result<(), PgInspectionError> {
    let valid: bool = sqlx::query_scalar(
        r#"
        SELECT EXISTS (
            SELECT 1
            FROM users u
            JOIN user_branches ub ON ub.user_id = u.id
            WHERE u.id = $1
              AND ub.branch_id = $2
              AND u.is_active = TRUE
              AND u.team = $3
              AND u.roles @> ARRAY['MECHANIC']::TEXT[]
        )
        "#,
    )
    .bind(*mechanic_id.as_uuid())
    .bind(*branch_id.as_uuid())
    .bind(console_identity_domain::Team::Prevention.as_db_str())
    .fetch_one(tx.as_mut())
    .await?;

    if valid {
        Ok(())
    } else {
        Err(KernelError::validation(
            "inspection schedule mechanic must be an active prevention mechanic in the branch",
        )
        .into())
    }
}
