// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whose leave one account may decide, as a filter: the rule `require_decision` applies to a
//! single request, so a list of requests to decide never offers one the decision would refuse.
use super::*;
use console_platform_authz::{
    Feature,
    cedar_pbac::{
        actions::leave_manage,
        visible::{EmployeeVisibility, load_facts},
    },
};
use sqlx::Transaction;
use uuid::Uuid;

/// More accounts than this are not evaluated one by one: the employee reads a neutral wording.
const MAX_CANDIDATES: usize = 20;

/// Whether the account `u` may hold a decision on anybody's leave at all.
macro_rules! may_hold_decision {
    () => {
        "(u.roles && ARRAY['ADMIN', 'SUPER_ADMIN'] OR EXISTS ( \
               SELECT 1 FROM access_grants ag \
               JOIN access_role_lines line ON line.org_id = ag.org_id AND line.role_id = ag.role_id \
               WHERE ag.org_id = u.org_id AND ag.account_id = u.id AND ag.status = 'ACTIVE' \
                 AND ag.valid_from <= now() AND (ag.valid_to IS NULL OR ag.valid_to > now()) \
                 AND ((line.domain = 'leave' AND 'approve' = ANY(line.levels)) \
                   OR (line.domain = 'hr_basic' AND 'edit' = ANY(line.levels)))))"
    };
}

pub struct DecisionScope {
    approves: EmployeeVisibility,
    manages: EmployeeVisibility,
    every_branch: bool,
    own_branches: Option<UserId>,
}

impl DecisionScope {
    pub async fn load(
        tx: &mut Transaction<'_, Postgres>,
        org: OrgId,
        user: UserId,
    ) -> Result<Self, PgLeaveError> {
        let facts = load_facts(tx, org, *user.as_uuid()).await?;
        let visible = |feature: Feature| {
            facts
                .visible_employees(feature.as_str())
                .map_err(|error| KernelError::internal(error.to_string()))
        };
        let roles: Vec<_> = facts.roles().iter().map(String::as_str).collect();
        let by_role = |member: bool| {
            leave_manage::decide(&user.to_string(), &org.to_string(), &roles, false, member)
                .map_err(KernelError::internal)
        };
        Ok(Self {
            approves: visible(Feature::LeaveApprove)?,
            manages: visible(Feature::EmployeeDirectoryManage)?,
            every_branch: by_role(false)?,
            own_branches: by_role(true)?.then_some(user),
        })
    }

    /// Needs the employee as `e` and their resolved assignment as `ea`; `branch` is the column
    /// holding the branch the request is routed to.
    pub fn push(&self, query: &mut QueryBuilder<Postgres>, branch: &str) {
        query.push("(");
        query.push_bind(self.every_branch);
        query.push(format!(
            " OR EXISTS (SELECT 1 FROM user_branches ub WHERE ub.org_id = e.org_id AND ub.branch_id = {branch} AND ub.user_id = "
        ));
        query.push_bind(self.own_branches.map(|user| *user.as_uuid()));
        query.push(") OR ");
        self.approves.push(query);
        query.push(" OR ");
        self.manages.push(query);
        query.push(")");
    }
}

#[derive(sqlx::FromRow)]
pub(crate) struct Decider {
    pub id: Uuid,
    /// Whether the account is linked to its person record, which a decision needs.
    pub linked: bool,
    pub name: String,
    pub position: Option<String>,
}

/// The people who may decide `requester`'s leave routed to `branch`, or `None` when there are too
/// many accounts to evaluate each one.
pub(crate) async fn deciders(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    requester: UserId,
    (employee, branch): (Uuid, Uuid),
) -> Result<Option<Vec<Decider>>, PgLeaveError> {
    let asked = accounts(tx, org, requester, employee, Some(MAX_CANDIDATES + 1)).await?;
    if asked.len() > MAX_CANDIDATES {
        return Ok(None);
    }
    let mut found = Vec::new();
    for account in asked {
        if decides(tx, org, account.id, (employee, branch)).await? {
            found.push(account);
        }
    }
    Ok(Some(found))
}

/// The accounts that may hold a decision on `requester`'s leave anywhere, their colleagues first. An
/// account can outlive the employment of its person, who then decides nothing.
pub(crate) async fn accounts(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    requester: UserId,
    employee: Uuid,
    limit: Option<usize>,
) -> Result<Vec<Decider>, PgLeaveError> {
    Ok(sqlx::query_as(concat!(
        "SELECT u.id, COALESCE(NULLIF(btrim(te.name), ''), u.display_name) AS name, \
                COALESCE(NULLIF(btrim(title.label), ''), NULLIF(btrim(te.position), '')) AS position, \
                people.checker_person IS NOT NULL AS linked \
         FROM person_accounts_current u \
         CROSS JOIN LATERAL console_decision_people($1, $2, u.id) people \
         LEFT JOIN person_employees_current te ON te.org_id = u.org_id AND te.id = u.employee_id \
         LEFT JOIN job_titles title ON title.org_id = te.org_id AND title.id = te.job_title_id \
         LEFT JOIN person_employees_current own ON own.org_id = u.org_id AND own.id = $3 \
         WHERE u.org_id = $1 AND u.is_active AND u.id <> $2 \
           AND (people.maker_person = people.checker_person) IS NOT TRUE \
           AND (te.id IS NULL OR entity_employment_status_on(entity_today(), te.hire_on, te.exit_on, te.employment_status) NOT IN ('EXITED', 'VOIDED')) \
           AND ",
        may_hold_decision!(),
        " ORDER BY (te.org_unit_id = own.org_unit_id) DESC NULLS LAST, 2, u.id LIMIT $4"
    ))
    .bind(org.as_uuid())
    .bind(requester.as_uuid())
    .bind(employee)
    .bind(limit.map(|limit| i64::try_from(limit).unwrap_or(i64::MAX)))
    .fetch_all(tx.as_mut())
    .await?)
}

/// Who among `accounts` may read which of `requests` now, as (account, request): the person who asked, and
/// whoever may decide for them.
pub async fn readers(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    accounts: &[Uuid],
    requests: &[Uuid],
) -> Result<Vec<(Uuid, Uuid)>, PgLeaveError> {
    let asked: Vec<Uuid> = sqlx::query_scalar(concat!(
        "SELECT u.id FROM person_accounts_current u \
         WHERE u.org_id = $1 AND u.id = ANY($2) AND u.is_active AND (",
        may_hold_decision!(),
        " OR EXISTS (SELECT 1 FROM leave_requests lr \
             WHERE lr.org_id = $1 AND lr.id = ANY($3) AND lr.requester_user_id = u.id))"
    ))
    .bind(org.as_uuid())
    .bind(accounts)
    .bind(requests)
    .fetch_all(tx.as_mut())
    .await?;
    let mut found = Vec::new();
    for account in asked {
        let scope = DecisionScope::load(tx, org, UserId::from_uuid(account)).await?;
        let mut query = QueryBuilder::<Postgres>::new(
            "SELECT lr.id FROM leave_requests lr \
             JOIN person_employees_current e ON e.org_id = lr.org_id AND e.id = lr.subject_employee_id \
             LEFT JOIN employment_resolved_assignments ea ON ea.org_id = e.org_id AND ea.employee_id = e.id \
             WHERE lr.org_id = ",
        );
        query.push_bind(*org.as_uuid()).push(" AND lr.id = ANY(");
        query.push_bind(requests.to_vec());
        query.push(") AND (lr.requester_user_id = ");
        query.push_bind(account).push(" OR ");
        scope.push(&mut query, "lr.branch_id");
        query.push(")");
        let readable: Vec<Uuid> = query.build_query_scalar().fetch_all(tx.as_mut()).await?;
        found.extend(readable.into_iter().map(|request| (account, request)));
    }
    Ok(found)
}

/// Whether `account` may decide the leave of `employee` routed to `branch`.
pub(crate) async fn decides(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    account: Uuid,
    (employee, branch): (Uuid, Uuid),
) -> Result<bool, PgLeaveError> {
    let scope = DecisionScope::load(tx, org, UserId::from_uuid(account)).await?;
    let mut query = QueryBuilder::<Postgres>::new(
        "SELECT EXISTS (SELECT 1 FROM person_employees_current e \
         LEFT JOIN employment_resolved_assignments ea ON ea.org_id = e.org_id AND ea.employee_id = e.id \
         CROSS JOIN (SELECT ",
    );
    query
        .push_bind(branch)
        .push("::uuid AS branch_id) request WHERE e.id = ");
    query.push_bind(employee).push(" AND ");
    scope.push(&mut query, "request.branch_id");
    query.push(")");
    Ok(query.build_query_scalar().fetch_one(tx.as_mut()).await?)
}
