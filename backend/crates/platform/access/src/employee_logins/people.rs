// SPDX-License-Identifier: LicenseRef-Proprietary
//! The people a sheet names, and why one of them gets no code.
use console_kernel_core::OrgId;
use console_platform_authz::access::hired_again_tx;
use console_platform_authz::custom_role_features_tx;
use sqlx::{Postgres, Transaction};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::{EmployeeLoginIn, Renew};
use crate::error::AccessResult;

/// How far back a lost answer can lie when the same person presses again.
const UNANSWERED: Duration = Duration::minutes(10);
/// How long before the first working day a slip may be handed out.
const AHEAD_DAYS: i32 = 7;

#[derive(sqlx::FromRow)]
pub(super) struct Person {
    pub(super) id: Uuid,
    pub(super) name: Option<String>,
    pub(super) employee_number: Option<String>,
    pub(super) workplace: Option<String>,
    pub(super) org_unit: Option<String>,
    employment_status: Option<String>,
    /// The first working day of somebody who starts within the next [`AHEAD_DAYS`].
    pub(super) starts_at: Option<OffsetDateTime>,
    pub(super) account: Option<Uuid>,
    active: bool,
    has_access: bool,
    /// An exit closed the login, and the person works here again.
    #[sqlx(default)]
    hired_again: bool,
    pub(super) signed_in_at: Option<OffsetDateTime>,
    pub(super) code_issued_at: Option<OffsetDateTime>,
}

impl Person {
    /// Why this person gets no code here, if so.
    pub(super) fn left_out(
        &self,
        renew: Option<Renew>,
        now: OffsetDateTime,
    ) -> Option<&'static str> {
        let kept = |issued: OffsetDateTime| match renew {
            None => true,
            Some(Renew::Unanswered) => issued < now - UNANSWERED,
            Some(Renew::All) => false,
        };
        match self.employment_status.as_deref() {
            None => Some("NOT_FOUND"),
            Some("EXITED") => Some("LEFT"),
            Some("PRE_HIRE") if self.starts_at.is_none() => Some("NOT_STARTED"),
            // A closed login keeps its passkeys while it opens the leaver's own papers. Without a role it gets a code,
            // which opens it again unless somebody has blocked it.
            _ if !self.active && self.has_access && !self.hired_again => Some("STOPPED"),
            _ if !self.active => self.has_access.then_some("HAS_ACCESS"),
            _ if self.signed_in_at.is_some() => Some("SIGNED_IN"),
            _ if self.has_access => Some("HAS_ACCESS"),
            _ if self.code_issued_at.is_some_and(kept) => Some("HAS_CODE"),
            _ => None,
        }
    }
}

/// The people named, by workplace, team and name: the order the slips are handed out in.
pub(super) async fn people(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    wanted: &[EmployeeLoginIn],
    now: OffsetDateTime,
) -> AccessResult<Vec<Person>> {
    let ids: Vec<Uuid> = wanted.iter().map(|e| e.employee_id).collect();
    // LIMIT 1 asks for one person's place: joined, a database without statistics works out everybody's for each person.
    let mut people: Vec<Person> = sqlx::query_as(
        "SELECT w.id, e.name, e.employee_number, e.org_unit, \
                COALESCE((SELECT r.name FROM workplace_revisions r \
                     WHERE r.org_id = $1 AND r.workplace_id = a.workplace_id \
                     ORDER BY r.effective_from > entity_today(), abs(r.effective_from - entity_today()), r.version DESC \
                     LIMIT 1), e.worksite_name) AS workplace, \
                entity_employment_status_on(entity_today(), e.hire_on, e.exit_on, e.employment_status) AS employment_status, \
                CASE WHEN e.hire_on > entity_today() AND e.hire_on <= entity_today() + $4 \
                     THEN e.hire_on::timestamp AT TIME ZONE 'Asia/Seoul' END AS starts_at, \
                u.id AS account, \
                COALESCE(u.is_active, true) AS active, \
                COALESCE(u.is_tenant_ops OR cardinality(u.roles) > 0, false) OR EXISTS ( \
                    SELECT 1 FROM access_grants g WHERE g.org_id = $1 AND g.account_id = u.id \
                       AND g.status <> 'REVOKED' AND (g.valid_to IS NULL OR g.valid_to > $3)) AS has_access, \
                (SELECT min(c.created_at) FROM auth_webauthn_credentials c WHERE c.user_id = u.id) AS signed_in_at, \
                (SELECT max(c.issued_at) FROM auth_bootstrap_credentials c WHERE c.user_id = u.id \
                    AND c.redeemed_at IS NULL AND c.consumed_at IS NULL AND c.revoked_at IS NULL \
                    AND c.expires_at > $3) AS code_issued_at \
           FROM (SELECT DISTINCT id FROM unnest($2::uuid[]) id) w \
           LEFT JOIN person_employees_current e ON e.org_id = $1 AND e.id = w.id \
                AND e.voided_at IS NULL AND e.merged_into_employee_id IS NULL \
           LEFT JOIN LATERAL (SELECT r.workplace_id FROM employment_resolved_assignments r \
                WHERE r.org_id = $1 AND r.employee_id = e.id LIMIT 1) a ON true \
           LEFT JOIN users u ON u.org_id = $1 AND u.employee_id = e.id \
          ORDER BY workplace NULLS LAST, e.org_unit NULLS LAST, e.name, w.id",
    )
    .bind(org)
    .bind(ids)
    .bind(now)
    .bind(AHEAD_DAYS)
    .fetch_all(tx.as_mut())
    .await?;
    for person in &mut people {
        if let (Some(account), false) = (person.account, person.has_access)
            && (person.signed_in_at.is_none() || !person.active)
        {
            person.has_access = !custom_role_features_tx(tx, OrgId::from_uuid(org), account)
                .await?
                .is_empty();
        }
        if let (Some(account), false) = (person.account, person.active) {
            person.hired_again = hired_again_tx(tx, OrgId::from_uuid(org), account).await?;
        }
    }
    Ok(people)
}
