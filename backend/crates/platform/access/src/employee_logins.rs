// SPDX-License-Identifier: LicenseRef-Proprietary
//! Plain logins for many employees at once (`POST /api/v1/access/invites/employees`): the accounts still
//! missing and a first sign-in code for each person who holds none, in one transaction behind one passkey. It
//! never gives a role; whoever has one goes the one-person way.

use std::collections::HashSet;

use console_identity_adapter_postgres::PgOrgError;
use console_identity_adapter_postgres::sign_in_id::parse_login;
use console_identity_adapter_postgres::users::create::create_user_in_tx;
use console_identity_application::CreateUserCommand;
use console_kernel_core::{OrgId, TraceContext};
use console_platform_authz::{Principal, custom_role_features_tx};
use console_platform_db::with_audits;
use console_platform_provisioning::{FirstCodeLife, ProvisioningError};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::AccessService;
use crate::actor::{Actor, verify_step_up};
use crate::dto::StepUp;
use crate::error::{AccessError, AccessResult};
use crate::invites::{INVITE_OTP_TTL_HOURS, require_invite_authority};
use crate::ops_holders::map_org_err;

/// One transaction stays well inside the request's 30 seconds.
pub const MAX_EMPLOYEES: usize = 1000;
const LOGIN_MAX: usize = 32;
/// How far back a lost answer can lie when the same person presses again.
const UNANSWERED: Duration = Duration::minutes(10);
/// How long before the first working day a slip may be handed out.
const AHEAD_DAYS: i32 = 7;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmployeeLoginsIn {
    pub employees: Vec<EmployeeLoginIn>,
    /// Which codes still open end with a new one; none by default, since they may be handed out already.
    #[serde(default)]
    pub renew: Option<Renew>,
    #[serde(default)]
    pub step_up: Option<StepUp>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmployeeLoginIn {
    pub employee_id: Uuid,
    /// A suggestion for a new account: a taken one gets a number behind it. None takes the default.
    #[serde(default)]
    pub sign_in_id: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Renew {
    All,
    /// The codes of the last minutes only: the answer that held them never came.
    Unanswered,
}

#[derive(sqlx::FromRow)]
struct Person {
    id: Uuid,
    name: Option<String>,
    employee_number: Option<String>,
    workplace: Option<String>,
    org_unit: Option<String>,
    employment_status: Option<String>,
    /// The first working day of somebody who starts within the next [`AHEAD_DAYS`].
    starts_at: Option<OffsetDateTime>,
    account: Option<Uuid>,
    active: bool,
    has_access: bool,
    signed_in_at: Option<OffsetDateTime>,
    code_issued_at: Option<OffsetDateTime>,
}

impl Person {
    /// Why this person gets no code here, if so.
    fn left_out(&self, renew: Option<Renew>, now: OffsetDateTime) -> Option<&'static str> {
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
            _ if !self.active => self.has_access.then_some("STOPPED"),
            _ if self.signed_in_at.is_some() => Some("SIGNED_IN"),
            _ if self.has_access => Some("HAS_ACCESS"),
            _ if self.code_issued_at.is_some_and(kept) => Some("HAS_CODE"),
            _ => None,
        }
    }
}

/// Codes for everybody named who never signed in and holds no open one; the others come back with why not, those who
/// signed in with when, so that somebody else's sign-in is noticed. The answer is the only place the codes ever stand.
///
/// # Errors
/// 403 without the right to manage accounts, 401 without a fresh passkey, 422 for no or too many people.
pub async fn create(
    s: &AccessService,
    p: Principal,
    mut body: EmployeeLoginsIn,
) -> AccessResult<Value> {
    if body.employees.is_empty() || body.employees.len() > MAX_EMPLOYEES {
        return Err(AccessError::invalid(
            "batch_too_large",
            "send 1 to 1000 employees",
        ));
    }
    let step_up = body.step_up.take();
    verify_step_up(s, &p, step_up).await?;
    let bootstrap = s.bootstrap.clone();
    with_audits::<_, _, AccessError>(&s.pool, p.org_id, move |tx| {
        Box::pin(async move {
            let actor = Actor::load(tx, &p).await?;
            require_invite_authority(&actor)?;
            let org = actor.org();
            let org_id = *org.as_uuid();
            sqlx::query("SELECT set_config('app.current_actor', $1, true)")
                .bind(actor.id().to_string())
                .execute(tx.as_mut())
                .await?;
            // One sheet at a time per company: the later one sees the accounts of the first and ends its codes.
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('access.employee_logins:' || $1, 0))")
                .bind(org_id.to_string())
                .execute(tx.as_mut())
                .await?;
            let now = OffsetDateTime::now_utc();
            let people = people(tx, org_id, &body.employees, now).await?;
            let suggested = |id: Uuid| {
                (body.employees.iter())
                    .find(|e| e.employee_id == id)
                    .and_then(|e| e.sign_in_id.as_deref())
            };
            let (mut issued, mut left_out, mut events) = (Vec::new(), Vec::new(), Vec::new());
            for person in &people {
                let signed_in_at = (person.signed_in_at)
                    .map(console_kernel_core::rfc3339)
                    .transpose()?;
                let skip = |reason: &str| {
                    json!({
                        "employee_id": person.id, "name": person.name,
                        "employee_number": person.employee_number, "reason": reason,
                        "account_id": person.account, "signed_in_at": signed_in_at,
                    })
                };
                if let Some(reason) = person.left_out(body.renew, now) {
                    left_out.push(skip(reason));
                    continue;
                }
                let account = match person.account {
                    Some(account) => account,
                    None => {
                        let sign_in_id = match suggested(person.id) {
                            Some(wanted) => Some(free_login(tx, org_id, wanted).await?),
                            None => None,
                        };
                        let command = CreateUserCommand {
                            actor: p.user_id,
                            display_name: person.name.clone().unwrap_or_default(),
                            employee_id: Some(person.id),
                            phone: None,
                            team: None,
                            roles: Vec::new(),
                            branch_ids: Vec::new(),
                            sign_in_id,
                            trace: TraceContext::generate(),
                            occurred_at: now,
                        };
                        let (user, event) = match create_user_in_tx(tx, org, &command).await {
                            Ok(made) => made,
                            // The last working day is over and the exit not carried out yet.
                            Err(PgOrgError::Domain(why))
                                if why.code == Some("account_link.refuse.employee_left") =>
                            {
                                left_out.push(skip("LEFT"));
                                continue;
                            }
                            Err(error) => return Err(map_org_err(error)),
                        };
                        events.push(event);
                        *user.id.as_uuid()
                    }
                };
                let (code, audited) = match bootstrap
                    .issue_first_sign_in_tx(
                        tx,
                        Some(p.user_id),
                        account,
                        org,
                        now,
                        FirstCodeLife {
                            otherwise: Duration::hours(INVITE_OTP_TTL_HOURS),
                            starts_at: person.starts_at,
                        },
                    )
                    .await
                {
                    Ok(issue) => issue,
                    // Signed in since they were read above, or blocked by somebody.
                    Err(ProvisioningError::UserAlreadyHasPasskey) => {
                        left_out.push(skip("SIGNED_IN"));
                        continue;
                    }
                    Err(ProvisioningError::InvalidBootstrapCredential) => {
                        left_out.push(skip("STOPPED"));
                        continue;
                    }
                    // No open job is left, though this row's own dates do not say so.
                    Err(ProvisioningError::Conflict(why)) if why == "employment_ended" => {
                        left_out.push(skip("LEFT"));
                        continue;
                    }
                    Err(error) => return Err(AccessError::internal(error)),
                };
                events.extend(audited);
                issued.push(json!({
                    "employee_id": person.id,
                    "account_id": account,
                    "name": person.name,
                    "employee_number": person.employee_number,
                    "workplace": person.workplace,
                    "org_unit": person.org_unit,
                    "sign_in_id": sign_in_id(tx, org_id, account).await?,
                    "otp": code.token.as_str(),
                    "expires_at": console_kernel_core::rfc3339(code.expires_at)?,
                    "starts_at": code.starts_at.map(console_kernel_core::rfc3339).transpose()?,
                    "asks_birth_date": code.asks_birth_date,
                    "replaced": person.code_issued_at.is_some(),
                }));
            }
            Ok((json!({"issued": issued, "left_out": left_out}), events))
        })
    })
    .await
}

/// The people named, by workplace, team and name: the order the slips are handed out in.
async fn people(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    wanted: &[EmployeeLoginIn],
    now: OffsetDateTime,
) -> AccessResult<Vec<Person>> {
    let ids: Vec<Uuid> = wanted.iter().map(|e| e.employee_id).collect();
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
           LEFT JOIN employment_resolved_assignments a ON a.org_id = $1 AND a.employee_id = e.id \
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
    }
    Ok(people)
}

/// `wanted`, or the first of `wanted2`, `wanted3`… nobody holds or held.
async fn free_login(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    wanted: &str,
) -> AccessResult<String> {
    let login = parse_login(wanted).map_err(map_org_err)?;
    // Room for the number; a separator must not end up before it twice.
    let base = login[..login.len().min(LOGIN_MAX - 4)].trim_end_matches(['.', '_', '-']);
    let held: HashSet<String> = sqlx::query_scalar(
        "SELECT login FROM user_sign_in_ids WHERE org_id = $1 AND starts_with(login, $2)",
    )
    .bind(org)
    .bind(base)
    .fetch_all(tx.as_mut())
    .await?
    .into_iter()
    .collect();
    if !held.contains(&login) {
        return Ok(login);
    }
    (2..=9999)
        .map(|n| format!("{base}{n}"))
        .find(|candidate| !held.contains(candidate))
        .ok_or_else(|| AccessError::internal("no free sign-in id"))
}

async fn sign_in_id(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    account: Uuid,
) -> AccessResult<Option<String>> {
    Ok(sqlx::query_scalar(
        "SELECT s.login || '@' || o.slug FROM user_sign_in_ids s JOIN organizations o ON o.id = s.org_id \
          WHERE s.org_id = $1 AND s.user_id = $2 AND s.retired_at IS NULL",
    )
    .bind(org)
    .bind(account)
    .fetch_optional(tx.as_mut())
    .await?)
}
