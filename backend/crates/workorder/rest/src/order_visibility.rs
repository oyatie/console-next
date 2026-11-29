// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[derive(Debug, Clone)]
pub(super) struct OrderVisibility {
    all: BranchScope,
    assigned: BranchScope,
    user: UserId,
}
impl OrderVisibility {
    pub(super) fn new(principal: &Principal) -> Result<Self, RestError> {
        let scope = |features: &[Feature]| {
            console_platform_authz::visible_feature_scope(principal, features)
                .unwrap_or_else(|_| BranchScope::Branches(Default::default()))
        };
        let all = if has_org_wide_queue_triage(principal) {
            BranchScope::All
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
            &self.all,
            BranchColumn::new("w.branch_id").map_err(RestError::from_kernel)?,
        );
        if !self.assigned.is_empty() && self.all != BranchScope::All {
            sql.push(" OR (");
            push_branch_scope_filter(
                sql,
                &self.assigned,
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
