// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
pub use console_support_application::{DeskOption, DeskOptionKind as OptionKind, DeskOptionPage};

impl PgSupportStore {
    pub async fn desk_options(
        &self,
        scope: BranchScope,
        kind: OptionKind,
        branch: Option<BranchId>,
        site: Option<SiteId>,
        search: String,
        offset: i64,
    ) -> Result<DeskOptionPage, PgSupportError> {
        if offset < 0 || search.chars().count() > 200 {
            return Err(KernelError::validation("invalid option search").into());
        }
        if branch.is_some_and(|b| !scope.allows(b)) {
            return Err(KernelError::not_found("branch not found").into());
        }
        if kind != OptionKind::Branch && branch.is_none() {
            return Err(KernelError::validation("select a branch first").into());
        }
        if kind == OptionKind::WorkOrder && site.is_none() {
            return Err(KernelError::validation("select a site first").into());
        }
        let branches = match scope {
            BranchScope::All => None,
            BranchScope::Branches(ids) => {
                Some(ids.into_iter().map(|id| *id.as_uuid()).collect::<Vec<_>>())
            }
        };
        let sql = match kind {
            OptionKind::Branch => {
                "SELECT id,id AS branch_id,name AS label FROM branches WHERE deactivated_at IS NULL"
            }
            OptionKind::Assignee => {
                "SELECT u.id,ub.branch_id,u.display_name AS label FROM person_accounts_current u JOIN user_branches ub ON ub.org_id=u.org_id AND ub.user_id=u.id WHERE u.is_active"
            }
            OptionKind::Site => {
                "SELECT s.id,s.branch_id,concat_ws(' · ',c.name,s.name) AS label FROM registry_sites s JOIN registry_customers c ON c.id=s.customer_id AND c.org_id=s.org_id"
            }
            OptionKind::WorkOrder => {
                "SELECT w.id,w.branch_id,w.request_no AS label FROM work_orders w WHERE w.site_id=$5"
            }
        };
        // SQL fragments are fixed constants. User input is always bound.
        let scoped = sqlx::AssertSqlSafe(format!(
            "SELECT id,branch_id,label FROM ({sql}) options WHERE ($1::uuid[] IS NULL OR branch_id=ANY($1)) AND ($2::uuid IS NULL OR branch_id=$2) AND position(lower($3) in lower(label))>0 ORDER BY label,id LIMIT 26 OFFSET $4"
        ));
        let org = current_org().map_err(KernelError::from)?;
        let mut options = with_org_conn::<_, _, PgSupportError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let mut query = sqlx::query(scoped)
                    .bind(branches)
                    .bind(branch.map(|b| *b.as_uuid()))
                    .bind(search.trim())
                    .bind(offset);
                if kind == OptionKind::WorkOrder {
                    query = query.bind(site.map(|s| *s.as_uuid()));
                }
                query
                    .fetch_all(tx.as_mut())
                    .await?
                    .into_iter()
                    .map(|r| {
                        Ok(DeskOption {
                            id: r.try_get("id")?,
                            branch_id: BranchId::from_uuid(r.try_get("branch_id")?),
                            label: r.try_get("label")?,
                        })
                    })
                    .collect::<Result<Vec<_>, PgSupportError>>()
            })
        })
        .await?;
        let next_offset = (options.len() > 25).then_some(offset.saturating_add(25));
        options.truncate(25);
        Ok(DeskOptionPage {
            items: options,
            next_offset,
        })
    }

    pub(super) async fn acceptance_history(
        &self,
        ticket: SupportTicketId,
    ) -> Result<Vec<TicketAcceptanceView>, PgSupportError> {
        let org = current_org().map_err(KernelError::from)?;
        with_org_conn::<_, _, PgSupportError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                sqlx::query(sqlx::AssertSqlSafe(format!(
                    "{ACCEPTANCE_SELECT} WHERE a.ticket_id=$1 ORDER BY a.occurred_at DESC,a.id DESC"
                )))
                .bind(ticket.as_uuid())
                .fetch_all(tx.as_mut())
                .await?
                .iter()
                .map(acceptance_from_row)
                .collect()
            })
        })
        .await
    }
}
