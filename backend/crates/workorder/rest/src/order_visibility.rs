// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_kernel_core::BranchAudience;

#[derive(Debug, Clone)]
pub(super) struct OrderVisibility {
    all: BranchAudience,
    assigned: BranchAudience,
    user: UserId,
}
impl OrderVisibility {
    pub(super) fn new(principal: &Principal) -> Result<Self, RestError> {
        let scope = |features: &[Feature]| {
            console_platform_authz::feature_branches(principal, features)
                .unwrap_or_else(|_| BranchAudience::none())
        };
        let all = if has_org_wide_queue_triage(principal) {
            principal.session_branches()
        } else {
            scope(&[Feature::WorkOrderReadAll])
        };
        let assigned = scope(&[Feature::WorkOrderStart, Feature::WorkReportSubmit]);
        if all.is_empty() && assigned.is_empty() {
            return Err(RestError::from_kernel(KernelError::forbidden(
                "work-order access required",
            )));
        }
        Ok(Self {
            all,
            assigned,
            user: principal.user_id,
        })
    }
    pub(super) fn predicate(&self, sql: &mut QueryBuilder<Postgres>) -> Result<(), RestError> {
        sql.push("(");
        push_branch_scope_filter(
            sql,
            self.all.as_scope(),
            BranchColumn::new("w.branch_id").map_err(RestError::from_kernel)?,
        );
        if !self.assigned.is_empty() && !self.all.is_all() {
            sql.push(" OR (");
            push_branch_scope_filter(
                sql,
                self.assigned.as_scope(),
                BranchColumn::new("w.branch_id").map_err(RestError::from_kernel)?,
            );
            sql.push(" AND EXISTS(SELECT 1 FROM work_order_assignments a WHERE a.work_order_id=w.id AND a.mechanic_id=").push_bind(*self.user.as_uuid()).push("))");
        }
        sql.push(")");
        Ok(())
    }
    pub(super) async fn require_order(
        &self,
        pool: &PgPool,
        id: WorkOrderId,
    ) -> Result<(), RestError> {
        let mut query =
            QueryBuilder::<Postgres>::new("SELECT 1::integer FROM work_orders w WHERE w.id=");
        query.push_bind(*id.as_uuid()).push(" AND ");
        self.predicate(&mut query)?;
        let org = current_org()
            .map_err(KernelError::from)
            .map_err(RestError::from_kernel)?;
        let row = with_org_conn::<_, _, RestError>(pool, org, move |tx| {
            Box::pin(async move {
                Ok(query
                    .build_query_scalar::<i32>()
                    .fetch_optional(tx.as_mut())
                    .await?)
            })
        })
        .await?;
        row.map(|_| ()).ok_or_else(|| {
            RestError::from_kernel(KernelError::not_found("work order was not found"))
        })
    }
}

pub(super) fn observed_revision(
    headers: &HeaderMap,
) -> Result<Option<time::OffsetDateTime>, RestError> {
    headers
        .get("if-match")
        .map(|header| {
            let raw = header
                .to_str()
                .ok()
                .and_then(|h| h.strip_prefix('"'))
                .and_then(|h| h.strip_suffix('"'))
                .ok_or_else(|| {
                    RestError::bad_request("If-Match must contain a quoted timestamp")
                })?;
            time::OffsetDateTime::parse(raw, &Rfc3339)
                .map_err(|_| RestError::bad_request("invalid work-order revision"))
        })
        .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;
    use console_kernel_core::OrgId;
    use console_platform_authz::Role;

    #[test]
    fn executive_triage_keeps_the_verified_session_branch_ceiling() -> Result<(), RestError> {
        let own = BranchId::new();
        let outside = BranchId::new();
        for (membership, allowed_outside) in
            [(BranchScope::single(own), false), (BranchScope::All, true)]
        {
            let actor = Principal::new(
                UserId::new(),
                OrgId::new(),
                [Role::Executive].into(),
                membership,
            );
            let visibility = OrderVisibility::new(&actor)?;
            let queue = work_order_list_scope(&actor);
            assert!(visibility.all.allows(own) && queue.allows(own));
            assert_eq!(visibility.all.allows(outside), allowed_outside);
            assert_eq!(queue.allows(outside), allowed_outside);
        }
        Ok(())
    }
}
