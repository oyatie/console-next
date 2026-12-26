// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whose leave one account may decide, as a filter: the rule `require_decision` applies to a
//! single request, so a list of requests to decide never offers one the decision would refuse.
use super::*;
use console_platform_authz::{
    Feature,
    access::NodeRef,
    cedar_pbac::{
        actions::leave_manage,
        visible::{EmployeePlacement, EmployeeVisibility, load_facts},
    },
};
use sqlx::{Transaction, types::Json};
use uuid::Uuid;

/// More accounts than this are not evaluated one by one: the employee reads a neutral wording.
const MAX_CANDIDATES: usize = 20;

/// The live grants `ag` of the account `u` that may hold a decision on somebody's leave.
macro_rules! deciding_grants {
    () => {
        " FROM access_grants ag \
          JOIN access_role_lines line ON line.org_id = ag.org_id AND line.role_id = ag.role_id \
          WHERE ag.org_id = u.org_id AND ag.account_id = u.id AND ag.status = 'ACTIVE' \
            AND ag.valid_from <= now() AND (ag.valid_to IS NULL OR ag.valid_to > now()) \
            AND ((line.domain = 'leave' AND 'approve' = ANY(line.levels)) \
              OR (line.domain = 'hr_basic' AND 'edit' = ANY(line.levels)))"
    };
}

/// Whether the account `u` may hold a decision on anybody's leave at all.
macro_rules! may_hold_decision {
    () => {
        concat!(
            "(u.roles && ARRAY['ADMIN', 'SUPER_ADMIN'] OR EXISTS (SELECT 1",
            deciding_grants!(),
            "))"
        )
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

/// What an account may read leave by, before any rule is asked.
#[derive(sqlx::FromRow)]
struct Reader {
    id: Uuid,
    by_role: bool,
    /// Where its deciding grants stand.
    nodes: Vec<Uuid>,
    /// Which of the requests' branches it belongs to.
    branches: Vec<Uuid>,
}

#[derive(sqlx::FromRow)]
struct Asked {
    id: Uuid,
    requester_user_id: Uuid,
    branch_id: Option<Uuid>,
    placement: Json<EmployeePlacement>,
}

/// `None` for an account that was deactivated since it was listed, which leaves the others to be asked.
fn still_active<T>(facts: Result<T, KernelError>) -> Result<Option<T>, KernelError> {
    match facts {
        Err(error) if error.kind == ErrorKind::Forbidden => Ok(None),
        facts => facts.map(Some),
    }
}

/// Who among `accounts` may read which of `requests` now, as (account, request): the person who asked, and
/// whoever may decide for them.
pub async fn readers(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    accounts: &[Uuid],
    requests: &[Uuid],
) -> Result<Vec<(Uuid, Uuid)>, PgLeaveError> {
    let requests: Vec<Asked> = sqlx::query_as(
        "SELECT lr.id, lr.requester_user_id, lr.branch_id, jsonb_build_object('org_unit_id', e.org_unit_id, \
                'workplace_id', ea.workplace_id, 'legal_entity_id', ea.legal_entity_id) AS placement \
         FROM leave_requests lr \
         JOIN person_employees_current e ON e.org_id = lr.org_id AND e.id = lr.subject_employee_id \
         LEFT JOIN employment_resolved_assignments ea ON ea.org_id = e.org_id AND ea.employee_id = e.id \
         WHERE lr.org_id = $1 AND lr.id = ANY($2)",
    )
    .bind(org.as_uuid())
    .bind(requests)
    .fetch_all(tx.as_mut())
    .await?;
    let branches: Vec<Uuid> = requests
        .iter()
        .filter_map(|asked| asked.branch_id)
        .collect();
    let mut readers: Vec<Reader> = sqlx::query_as(concat!(
        "SELECT u.id, u.roles && ARRAY['ADMIN', 'SUPER_ADMIN'] AS by_role, \
                ARRAY(SELECT COALESCE(ag.org_unit_id, ag.workplace_id, ag.legal_entity_id, ag.org_id)",
        deciding_grants!(),
        ") AS nodes, \
                ARRAY(SELECT ub.branch_id FROM user_branches ub \
                       WHERE ub.org_id = $1 AND ub.user_id = u.id AND ub.branch_id = ANY($3)) AS branches \
         FROM person_accounts_current u WHERE u.org_id = $1 AND u.id = ANY($2) AND u.is_active"
    ))
    .bind(org.as_uuid())
    .bind(accounts)
    .bind(branches)
    .fetch_all(tx.as_mut())
    .await?;
    let mut found = Vec::new();
    for reader in &readers {
        let own = requests
            .iter()
            .filter(|asked| asked.requester_user_id == reader.id);
        found.extend(own.map(|asked| (reader.id, asked.id)));
    }
    readers.retain(|reader| reader.by_role || !reader.nodes.is_empty());
    // The company's nodes are the same for every account, so they are read once.
    let mut facts = None;
    for reader in &readers {
        facts = still_active(load_facts(tx, org, reader.id).await)?;
        if facts.is_some() {
            break;
        }
    }
    let Some(mut facts) = facts else {
        return Ok(found);
    };
    let refused = |error: String| PgLeaveError::from(KernelError::internal(error));
    for reader in readers {
        let near: Vec<_> = requests
            .iter()
            .map(|asked| (asked, asked.placement.node(org, &facts)))
            .filter(|(asked, node)| {
                let granted = |at: &NodeRef| reader.nodes.contains(&at.id);
                asked.requester_user_id != reader.id
                    && (reader.by_role || facts.path(*node).iter().any(granted))
            })
            .collect();
        if near.is_empty() {
            continue;
        }
        if still_active(facts.turn_to(tx, reader.id).await)?.is_none() {
            continue;
        }
        let roles: Vec<_> = facts.roles().iter().map(String::as_str).collect();
        for (asked, node) in near {
            let may = |feature: Feature| {
                facts
                    .authorize(feature.as_str(), node)
                    .map_err(|error| refused(error.to_string()))
            };
            if leave_manage::decide_with_approval(
                &reader.id.to_string(),
                &org.to_string(),
                &roles,
                may(Feature::LeaveApprove)?,
                may(Feature::EmployeeDirectoryManage)?,
                asked
                    .branch_id
                    .is_some_and(|branch| reader.branches.contains(&branch)),
            )
            .map_err(refused)?
            {
                found.push((reader.id, asked.id));
            }
        }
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
