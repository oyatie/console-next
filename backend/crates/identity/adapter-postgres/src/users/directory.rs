use crate::users::read::{DEFAULT_USER_LIMIT, escape_like};
use crate::users::rows_batch::fetch_directory_users_by_ids_tx;
use crate::{PgOrgError, PgOrgStore};
use console_identity_application::{
    DirectoryListQuery, MAX_DIRECTORY_PAGE_LIMIT, UserPage, UserSummary,
};
use console_kernel_core::{BranchScope, KernelError, UserId};
use console_platform_authz::access::NodeKind;
use console_platform_authz::cedar_pbac::visible::load_facts;
use console_platform_authz::{Feature, Principal};
use console_platform_db::with_org_snapshot;
use console_platform_request_context::current_org;
use sqlx::{Postgres, QueryBuilder};
use uuid::Uuid;

/// Only accounts of these branches. An employee's account belongs to the branch its person is at home in, since no
/// invite writes a membership any more; the old memberships decide for an employee without a live home branch and for
/// an account that belongs to no employee.
pub(crate) fn push_account_branches(builder: &mut QueryBuilder<Postgres>, branches: Vec<Uuid>) {
    builder
        .push("COALESCE((SELECT b.id = ANY(")
        .push_bind(branches.clone())
        .push(
            ") FROM employees e JOIN branches b \
               ON b.org_id = e.org_id AND b.id = e.home_branch_id AND b.deactivated_at IS NULL \
             WHERE e.org_id = u.org_id AND e.id = u.employee_id), \
             EXISTS (SELECT 1 FROM user_branches ub WHERE ub.user_id = u.id AND ub.branch_id = ANY(",
        )
        .push_bind(branches)
        .push(")))");
}

/// A branch filter never lets a reader infer branch membership from a department.
/// Both arrays come from the same ordered set of Cedar decisions.
fn push_departments(builder: &mut QueryBuilder<Postgres>, placements: &[(Uuid, Uuid)]) {
    if placements.is_empty() {
        return;
    }
    let (units, workplaces): (Vec<_>, Vec<_>) = placements.iter().copied().unzip();
    builder.push(
        " OR EXISTS (SELECT 1 FROM employees e
           JOIN employment_assignments a ON (a.org_id, a.employee_id) = (e.org_id, e.id)
           JOIN workplaces w ON (w.org_id, w.id, w.legal_entity_id) = (a.org_id, a.workplace_id, a.legal_entity_id)
           JOIN unnest(",
    ).push_bind(units).push("::uuid[], ").push_bind(workplaces).push(
        "::uuid[]) AS allowed(unit, site) ON (allowed.unit, allowed.site) = (e.org_unit_id, w.id)
         WHERE (e.org_id, e.id) = (u.org_id, u.employee_id)
           AND e.merged_into_employee_id IS NULL AND e.employment_status <> 'VOIDED'
           AND w.voided_at IS NULL AND a.superseded_at IS NULL
           AND a.valid_from <= entity_today() AND (a.valid_to IS NULL OR a.valid_to > entity_today()))",
    );
}

impl PgOrgStore {
    /// List people visible to a directory reader. Every filter is applied to
    /// both the count and page query, so `total` is the exact size of the
    /// filtered effective branch scope.
    pub async fn list_directory_people(
        &self,
        scope: &BranchScope,
        query: DirectoryListQuery,
    ) -> Result<UserPage, PgOrgError> {
        self.directory_page(scope, query, None).await
    }

    /// Include only accounts linked to a current employee at an authorized
    /// department and workplace. Department grants never supply a branch ID.
    pub async fn list_directory_for_reader(
        &self,
        principal: &Principal,
        scope: &BranchScope,
        query: DirectoryListQuery,
    ) -> Result<UserPage, PgOrgError> {
        if current_org().map_err(KernelError::from)? != principal.org_id {
            return Err(KernelError::forbidden("directory tenant mismatch").into());
        }
        let departments = principal.support.is_none()
            && query.branch_id.is_none()
            && !scope.is_all()
            && principal
                .scopes_for(Feature::EmployeeDirectoryRead)
                .any(|grant| grant.kind == NodeKind::Department);
        self.directory_page(scope, query, departments.then_some(principal.user_id))
            .await
    }

    async fn directory_page(
        &self,
        scope: &BranchScope,
        query: DirectoryListQuery,
        reader: Option<UserId>,
    ) -> Result<UserPage, PgOrgError> {
        let limit = query
            .limit
            .unwrap_or(DEFAULT_USER_LIMIT)
            .clamp(1, MAX_DIRECTORY_PAGE_LIMIT);
        let offset = query.offset.unwrap_or(0).max(0);
        // A requested branch is not an additional SQL predicate: it narrows
        // the effective authorization scope itself. Keeping the two EXISTS
        // predicates independent would admit a user that belongs to both an
        // allowed branch and the requested-but-forbidden branch, leaking the
        // identity and count through the latter filter.
        let scope = query.branch_id.map_or_else(
            || scope.clone(),
            |branch_id| scope.intersect(&BranchScope::single(branch_id)),
        );
        let result_scope = scope.clone();
        let search = query
            .search
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());
        let employee = query.employee_id;
        let without_role = query.without_role;
        let team = query.team;
        let roles = query.roles;
        let include_inactive = query.include_inactive;

        let push_filter = move |builder: &mut QueryBuilder<Postgres>,
                                placements: &[(Uuid, Uuid)]| {
            builder.push("(");
            if let BranchScope::Branches(branches) = &scope
                && !branches.is_empty()
            {
                let branch_ids: Vec<uuid::Uuid> =
                    branches.iter().map(|branch| *branch.as_uuid()).collect();
                push_account_branches(builder, branch_ids);
            } else {
                builder.push(if scope.is_all() { "TRUE" } else { "FALSE" });
            }
            push_departments(builder, placements);
            builder.push(")");
            if let Some(search) = &search {
                let escaped = escape_like(search);
                let login_part = escape_like(search.split('@').next().unwrap_or(search));
                // Display name, the employee number of the linked employee
                // record (0076 explicit link; same tenant by FK and RLS), or
                // any sign-in ID the account holds or held (#33: an old one stays
                // a searchable alias for good).
                builder
                    .push(" AND (LOWER(u.display_name) LIKE '%' || ")
                    .push_bind(escaped.clone())
                    .push(
                        " || '%' ESCAPE '\\' OR EXISTS (SELECT 1 FROM employees e \
                         WHERE e.id = u.employee_id AND e.org_id = u.org_id \
                           AND LOWER(e.employee_number) LIKE '%' || ",
                    )
                    .push_bind(escaped)
                    .push(" || '%' ESCAPE '\\')");
                if !login_part.is_empty() {
                    builder
                        .push(
                            " OR EXISTS (SELECT 1 FROM user_sign_in_ids s \
                             WHERE s.org_id = u.org_id AND s.user_id = u.id \
                               AND s.login LIKE '%' || ",
                        )
                        .push_bind(login_part)
                        .push(" || '%' ESCAPE '\\')");
                }
                builder.push(")");
            }
            if let Some(employee) = employee {
                builder.push(" AND u.employee_id = ").push_bind(employee);
            }
            if without_role {
                builder.push(
                    " AND u.employee_id IS NOT NULL AND NOT u.is_tenant_ops AND NOT EXISTS (\
                     SELECT 1 FROM access_grants g WHERE g.org_id = u.org_id AND g.account_id = u.id)",
                );
            }
            if let Some(team) = team {
                builder.push(" AND u.team = ").push_bind(team.as_db_str());
            }
            if !roles.is_empty() {
                builder.push(" AND u.roles && ").push_bind(roles.clone());
            }
            if !include_inactive {
                builder.push(" AND u.is_active = true");
            }
        };

        let org = current_org().map_err(KernelError::from)?;
        let (total, mut items) = with_org_snapshot::<_, (i64, Vec<UserSummary>), PgOrgError>(
            &self.pool,
            org,
            move |tx| {
                Box::pin(async move {
                    let placements = if let Some(actor) = reader {
                        load_facts(tx, org, *actor.as_uuid())
                            .await?
                            .permitted_department_placements(
                                Feature::EmployeeDirectoryRead.as_str(),
                            )
                            .map_err(|_| {
                                KernelError::unavailable("directory access decision unavailable")
                            })?
                    } else {
                        Vec::new()
                    };
                    let mut count_builder = QueryBuilder::<Postgres>::new(
                        "SELECT COUNT(*) FROM person_accounts_current u WHERE ",
                    );
                    push_filter(&mut count_builder, &placements);

                    let mut page_builder = QueryBuilder::<Postgres>::new(
                        "SELECT id FROM person_accounts_current u WHERE ",
                    );
                    push_filter(&mut page_builder, &placements);
                    // No deployment pins the database collation (neither the CI service nor
                    // deploy/apps/console/base/database.yaml sets one), so an unqualified
                    // ORDER BY display_name pages differently per environment. "und-x-icu"
                    // is the ICU root locale: identical on every server AND still the
                    // human-readable name order a directory needs. Do not swap it for "C",
                    // which is byte order and would file every uppercase and every Hangul
                    // name away from where a reader looks for it.
                    page_builder
                        .push(" ORDER BY u.display_name COLLATE \"und-x-icu\" ASC, u.id ASC LIMIT ")
                        .push_bind(limit)
                        .push(" OFFSET ")
                        .push_bind(offset);

                    let total = count_builder
                        .build_query_scalar::<i64>()
                        .fetch_one(tx.as_mut())
                        .await?;
                    let ids = page_builder
                        .build_query_scalar::<uuid::Uuid>()
                        .fetch_all(tx.as_mut())
                        .await?;
                    let items = fetch_directory_users_by_ids_tx(tx, &ids).await?;
                    Ok((total, items))
                })
            },
        )
        .await?;

        for user in &mut items {
            user.branch_ids
                .retain(|branch| result_scope.allows(*branch));
        }
        Ok(UserPage {
            items,
            limit,
            offset,
            total,
        })
    }
}
