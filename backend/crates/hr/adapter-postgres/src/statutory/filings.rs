use super::types::{FilingPage, FilingQuery};
use crate::authz::{Tier, authorize_hr_org_wide, hr_reach_in};
use crate::directory::access_log::{DirectoryAccess, access_event, actor_employee_id};
use crate::{HrError, HrService};
use console_compliance_domain::statutory::StatutoryRegister;
use console_platform_authz::{Feature, Principal};
use console_platform_db::with_audits;
use futures::future::BoxFuture;
use serde_json::json;
use sqlx::{PgConnection, Postgres, Transaction};

pub(super) async fn load(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    query: FilingQuery,
    register: &StatutoryRegister,
) -> Result<FilingPage, HrError> {
    let rows = super::filing_query::rows(tx, principal, &query, register).await?;
    let mut items = visible_tasks(tx, principal, &query, register, rows).await?;
    let pending = i64::try_from(items.iter().filter(|t| !t.resolved()).count()).unwrap_or(i64::MAX);
    if let Some(state) = &query.state {
        match state.as_str() {
            "PENDING" => items.retain(|t| !t.resolved()),
            "DONE" => items.retain(|t| t.resolved()),
            _ => return Err(HrError::validation("state must be PENDING or DONE")),
        }
    }
    let total = i64::try_from(items.len()).unwrap_or(i64::MAX);
    if let Some(after) = &query.after {
        let parts = after.split('|').collect::<Vec<_>>();
        if parts.len() != 4 {
            return Err(HrError::validation("invalid filing cursor"));
        }
        console_hr_domain::text::parse_yyyy_mm_dd(parts[0])?;
        uuid::Uuid::parse_str(parts[1])
            .map_err(|_| HrError::validation("invalid filing cursor"))?;
        items.retain(|t| {
            format!(
                "{}|{}|{}|{}",
                t.effective_date, t.event_id, t.kind, t.insurer
            ) > *after
        });
    }
    if let Some((created, id)) = &query.inbox_after {
        items.retain(|t| (t.created_at, t.inbox_id()) > (*created, id.clone()));
    }
    if query.inbox_as_of.is_some() {
        items.sort_by_key(|t| (t.created_at, t.inbox_id()));
    } else {
        items.sort_by_key(|t| {
            (
                t.effective_date.clone(),
                t.event_id,
                t.kind.clone(),
                t.insurer.clone(),
            )
        });
    }
    let limit = query.page_limit();
    let more = items.len() > limit;
    items.truncate(limit);
    let next = items.last().filter(|_| more).map(|t| {
        format!(
            "{}|{}|{}|{}",
            t.effective_date, t.event_id, t.kind, t.insurer
        )
    });
    Ok(FilingPage {
        items,
        total,
        pending,
        next,
    })
}
/// Whether `principal` reads sensitive filing facts, birthday-derived losses among them.
pub(super) fn reads_sensitive(principal: &Principal) -> bool {
    authorize_hr_org_wide(principal, Feature::EmployeeDirectoryManage).is_ok()
}

pub(super) async fn visible_tasks(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    query: &FilingQuery,
    register: &StatutoryRegister,
    rows: Vec<sqlx::postgres::PgRow>,
) -> Result<Vec<super::types::FilingTask>, HrError> {
    let mut items = Vec::new();
    for row in rows {
        if let Some(task) = super::filing_read::task(row, register)? {
            items.push(task);
        }
    }
    super::filing_placement::place_ages(tx, principal, &mut items).await?;
    if let Some(site) = query.workplace_id {
        items.retain(|t| t.workplace_id == Some(site));
    }
    if let Some(entity) = query.legal_entity_id {
        items.retain(|t| t.legal_entity_id == Some(entity));
    }
    let sensitive = reads_sensitive(principal);
    // A birthday-derived loss exposes the exact birth date even with masked facts.
    if !sensitive {
        items.retain(|t| t.kind != "AGE60");
    }
    for task in &mut items {
        task.can_record_sensitive_facts = sensitive;
        // Only the governed reveal opens a birth date; `birth_date_known` says whether one is recorded.
        task.applicability_facts.birth_date = None;
        if !sensitive {
            task.applicability_facts.monthly_income_won = None;
        }
    }
    Ok(items)
}

impl HrService {
    pub async fn insurance_filings(
        &self,
        principal: Principal,
        query: FilingQuery,
        register: StatutoryRegister,
    ) -> Result<FilingPage, HrError> {
        hr_reach_in(&principal, Feature::EmployeeDirectoryManage, Tier::Branch)?;
        with_audits::<_, _, HrError>(&self.pool, principal.org_id, move |tx| {
            Box::pin(async move {
                let page = load(tx, &principal, query, &register).await?;
                let ids = page.items.iter().map(|i| i.employee_id).collect::<Vec<_>>();
                let me = actor_employee_id(tx, &principal).await?;
                let event = access_event(
                    &principal,
                    DirectoryAccess::List,
                    &ids,
                    me,
                    json!({"view":"insurance_filings"}),
                )?;
                Ok((page, vec![event]))
            })
        })
        .await
    }
}

impl HrService {
    /// The shared queue uses the statutory read's visibility, masking and audit entry.
    pub async fn insurance_inbox_page(
        &self,
        principal: Principal,
        query: FilingQuery,
        register: StatutoryRegister,
        after: Option<(Option<time::OffsetDateTime>, time::OffsetDateTime, String)>,
    ) -> Result<(FilingPage, bool), HrError> {
        self.insurance_inbox_page_with_register(
            principal,
            query,
            |_| Box::pin(async { Ok(register) }),
            after,
            true,
        )
        .await
    }

    /// Refused readers do not load or decode the statutory register. `log_access` is false only for a read whose
    /// rows nobody is shown, such as resolving one inbox item for a command.
    pub async fn insurance_inbox_page_with_register(
        &self,
        principal: Principal,
        query: FilingQuery,
        register: impl for<'c> FnOnce(
            &'c mut PgConnection,
        ) -> BoxFuture<'c, Result<StatutoryRegister, HrError>>
        + Send
        + 'static,
        after: Option<(Option<time::OffsetDateTime>, time::OffsetDateTime, String)>,
        log_access: bool,
    ) -> Result<(FilingPage, bool), HrError> {
        hr_reach_in(&principal, Feature::EmployeeDirectoryManage, Tier::Branch)?;
        with_audits::<_, _, HrError>(&self.pool, principal.org_id, move |tx| {
            Box::pin(async move {
                let page =
                    super::filing_deadline::load(tx, &principal, &query, register, after).await?;
                if !log_access {
                    return Ok((page, Vec::new()));
                }
                let ids = page
                    .0
                    .items
                    .iter()
                    .map(|i| i.employee_id)
                    .collect::<Vec<_>>();
                let me = actor_employee_id(tx, &principal).await?;
                let event = access_event(
                    &principal,
                    DirectoryAccess::List,
                    &ids,
                    me,
                    json!({"view":"insurance_filings"}),
                )?;
                Ok((page, vec![event]))
            })
        })
        .await
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use console_kernel_core::{BranchScope, OrgId, UserId};

    #[tokio::test]
    async fn refused_inbox_reader_never_polls_the_register_loader() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://unused:unused@127.0.0.1:1/unused")
            .unwrap();
        let principal = Principal::new(
            UserId::new(),
            OrgId::new(),
            Default::default(),
            BranchScope::All,
        );
        let result = HrService::new(pool)
            .insurance_inbox_page_with_register(
                principal,
                FilingQuery::default(),
                |_| panic!("a refused reader must not load statutory rules"),
                None,
                true,
            )
            .await;
        assert_eq!(result.unwrap_err().status.as_u16(), 403);
    }
}
