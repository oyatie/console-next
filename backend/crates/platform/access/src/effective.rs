//! Effective access of one account (or the caller), the ops holder, and
//! the "ops usage log".

use std::collections::BTreeMap;

use console_kernel_core::OrgId;
use console_kernel_core::rfc3339;
use console_platform_authz::Principal;
use console_platform_authz::access::{
    AccessEngineError, AccessSlice, Domain, Enforcement, Level, NodePath, action_group,
    cedar::BULK_APPOINTMENT, load_access_subject, load_tenant_phase, only_hands_over_tx, work_day,
};
use console_platform_authz::cedar_pbac::actions::certificates::SETTINGS_MANAGE;
use console_platform_db::with_org_conn;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::AccessService;
use crate::actor::{Actor, read_actor};
use crate::caveats::caveats;
use crate::error::{AccessError, AccessResult};
use crate::grants_store::{self as store, ListFilter};
use crate::roles_store::lines_of;

fn fail_closed_decision<T>(
    result: Result<T, AccessEngineError>,
    support_reference: Option<&str>,
) -> Option<T> {
    match result {
        Ok(value) => Some(value),
        Err(error) => {
            tracing::error!(%error, ?support_reference, "Cedar access decision failed closed");
            None
        }
    }
}

/// One row per live grant × domain × level. An ENFORCED row is re-decided by
/// Cedar on the account's own slice; a denial there (a voided workplace, a broken
/// chain) reads `SCOPE_UNAVAILABLE`; every row of a deactivated account reads
/// `ACCOUNT_INACTIVE`.
async fn effective_of(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    account: Uuid,
    personal: bool,
) -> AccessResult<Value> {
    let (account_active, is_ops) = store::account(tx, org, account)
        .await?
        .ok_or_else(|| AccessError::not_found("account_not_found", "no such account"))?;
    let now = OffsetDateTime::now_utc();
    let phase = load_tenant_phase(tx, org).await?;
    let cached = console_platform_request_context::current_access_snapshot(org, account);
    let loaded;
    let subject = if let Some(access) = &cached {
        access.subject()
    } else {
        loaded = load_access_subject(tx, org, account, now).await?;
        &loaded
    };
    let held: BTreeMap<Uuid, _> = subject
        .grants
        .iter()
        .map(|g| (g.grant_id, g.scope.clone()))
        .collect();
    let support_ref = console_platform_request_context::current_audit_context()
        .map(|context| context.trace.trace_id().to_owned());
    let compiled;
    let slice = if let Some(access) = &cached {
        fail_closed_decision(access.slice(), support_ref.as_deref())
    } else {
        compiled = fail_closed_decision(AccessSlice::compile(subject), support_ref.as_deref());
        compiled.as_ref()
    };
    let mut decisions = serde_json::Map::new();
    if account_active && let Some(slice) = slice.as_ref() {
        for action in [BULK_APPOINTMENT, SETTINGS_MANAGE] {
            if let Some(allowed) = fail_closed_decision(
                slice.allows(action, &NodePath::tenant(org)),
                support_ref.as_deref(),
            ) {
                decisions.insert(action.to_owned(), json!(allowed));
            }
        }
    }
    let filter = ListFilter {
        account_id: Some(account),
        ..ListFilter::default()
    };
    let noticed = crate::notice::noticed(tx, org, account).await?;
    let mut entries = Vec::new();
    for grant in store::list(tx, org, &filter, phase, now).await? {
        let (version, scope_name): (i32, Option<String>) =
            sqlx::query_as("SELECT version, CASE WHEN $6 AND $4::uuid IS NOT NULL THEN access_review_scope_name($1,$3,$4,$5) END FROM access_roles WHERE org_id = $1 AND id = $2")
                .bind(org.as_uuid())
                .bind(grant.role_id)
                .bind(grant.scope.kind.as_str())
                .bind(grant.scope.node_id)
                .bind(now)
                .bind(personal && grant.account_active && matches!(grant.enforcement, Enforcement::Enforced))
                .fetch_one(tx.as_mut())
                .await?;
        let bare_scope = json!(grant.scope);
        let mut scope = bare_scope.clone();
        if let Some(name) = scope_name {
            scope["node_name"] = json!(name);
        }
        for line in lines_of(tx, org, grant.role_id, version).await? {
            for level in &line.levels {
                let enforcement = match grant.enforcement {
                    // people-self-46: a deactivated account uses nothing.
                    _ if !grant.account_active => "ACCOUNT_INACTIVE",
                    Enforcement::Enforced => {
                        let cedar =
                            held.get(&grant.id)
                                .zip(slice.as_ref())
                                .is_some_and(|(path, s)| {
                                    fail_closed_decision(
                                        s.allows(&action_group(line.domain, *level), path),
                                        support_ref.as_deref(),
                                    )
                                    .unwrap_or(false)
                                });
                        if cedar {
                            "ENFORCED"
                        } else {
                            "SCOPE_UNAVAILABLE"
                        }
                    }
                    other => match other {
                        Enforcement::Prepared => "PREPARED",
                        Enforcement::Scheduled => "SCHEDULED",
                        Enforcement::Ended => "ENDED",
                        Enforcement::Revoked => "REVOKED",
                        _ => "ROLE_INACTIVE",
                    },
                };
                entries.push(json!({
                    "caveats": caveats(line.domain, *level, grant.scope.kind),
                    "domain": line.domain, "level": level, "scope": if enforcement == "ENFORCED" { &scope } else { &bare_scope },
                    "grant_id": grant.id, "role_id": grant.role_id, "role_name_ko": grant.role_name_ko,
                    "valid_from": rfc3339(grant.valid_from)?,
                    "valid_to": grant.valid_to.map(rfc3339).transpose()?,
                    "enforcement": enforcement,
                    "noticed_at": noticed.get(&grant.id.to_string()).copied().map(rfc3339).transpose()?,
                }));
            }
        }
    }
    Ok(json!({
        "account_id": account, "is_ops": is_ops, "phase": phase.as_str(),
        "as_of": rfc3339(now)?, "entries": entries, "decisions": decisions,
    }))
}

pub async fn account(s: &AccessService, p: Principal, account: Uuid) -> AccessResult<Value> {
    read_actor(s, &p).await?.require_access(Level::View)?;
    let out = with_org_conn::<_, _, AccessError>(&s.pool, p.org_id, move |tx| {
        Box::pin(async move {
            let read = effective_of(tx, p.org_id, account, false).await?;
            crate::former_job::ask_tx(tx, &p, account, read).await
        })
    })
    .await?;
    Ok(out)
}

pub async fn me(s: &AccessService, p: Principal) -> AccessResult<Value> {
    let me = *p.user_id.as_uuid();
    let out = with_org_conn::<_, _, AccessError>(&s.pool, p.org_id, move |tx| {
        Box::pin(async move { effective_of(tx, p.org_id, me, true).await })
    })
    .await?;
    Ok(out)
}

pub(crate) async fn ops_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
) -> AccessResult<Value> {
    let rows = sqlx::query(
        "SELECT u.id, u.display_name,
                (SELECT s.login || '@' || o.slug
                   FROM user_sign_in_ids s
                   JOIN organizations o ON o.id = s.org_id
                  WHERE s.org_id = u.org_id AND s.user_id = u.id AND s.retired_at IS NULL
                  LIMIT 1) AS sign_in_id,
                EXISTS (SELECT 1 FROM auth_webauthn_credentials c WHERE c.user_id = u.id) AS has_passkey,
                EXISTS (SELECT 1 FROM recovery_contacts rc WHERE rc.org_id = u.org_id AND rc.user_id = u.id) AS has_recovery_contact,
                (SELECT count(*) FROM recovery_codes rcode
                  WHERE rcode.org_id = u.org_id AND rcode.user_id = u.id
                    AND rcode.consumed_at IS NULL AND rcode.revoked_at IS NULL) AS recovery_codes_remaining,
                COALESCE((SELECT h.designated_at FROM ops_account_holders h
                           WHERE h.org_id = u.org_id AND h.user_id = u.id AND h.released_at IS NULL
                           ORDER BY h.designated_at DESC LIMIT 1), u.created_at) AS designated_at
           FROM person_accounts_current u
          WHERE u.org_id = $1 AND u.is_tenant_ops AND u.is_active
          ORDER BY u.created_at, u.id",
    )
    .bind(org.as_uuid())
    .fetch_all(tx.as_mut())
    .await?;
    let Some(first) = rows.first() else {
        return Err(AccessError::not_found(
            "ops_account_missing",
            "this tenant has no ops account",
        ));
    };
    let holders = rows
        .iter()
        .map(|r| {
            Ok(json!({
                "account_id": r.try_get::<Uuid, _>("id")?,
                "display_name": r.try_get::<String, _>("display_name")?,
                "sign_in_id": r.try_get::<Option<String>, _>("sign_in_id")?,
                "has_passkey": r.try_get::<bool, _>("has_passkey")?,
                "has_recovery_contact": r.try_get::<bool, _>("has_recovery_contact")?,
                "recovery_codes_remaining": r.try_get::<i64, _>("recovery_codes_remaining")?,
                "designated_at": rfc3339(r.try_get("designated_at")?)?,
            }))
        })
        .collect::<AccessResult<Vec<_>>>()?;
    Ok(json!({
        "account_id": first.try_get::<Uuid, _>("id")?,
        "display_name": first.try_get::<String, _>("display_name")?,
        "max_holders": 2,
        "holders": holders,
    }))
}

/// Who can be named beside the only holder: the same conditions as the command asks, which lets a holder who has left
/// name somebody with roles too.
async fn ops_candidates_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: Uuid,
) -> AccessResult<Vec<Value>> {
    let today = work_day(OffsetDateTime::now_utc());
    let hands_over = only_hands_over_tx(tx, *org.as_uuid(), actor, today).await?;
    let rows: Vec<(Uuid, String, Option<String>)> = sqlx::query_as(
        "SELECT u.id, u.display_name, s.login || '@' || o.slug
           FROM person_accounts_current u JOIN organizations o ON o.id = u.org_id
           LEFT JOIN user_sign_in_ids s ON s.org_id = u.org_id AND s.user_id = u.id AND s.retired_at IS NULL
          WHERE u.org_id = $1 AND u.is_active AND NOT u.is_tenant_ops
            AND EXISTS (SELECT 1 FROM auth_webauthn_credentials c WHERE c.user_id = u.id)
            AND ($2 OR NOT EXISTS (SELECT 1 FROM access_grants g WHERE g.org_id = u.org_id AND g.account_id = u.id
                  AND g.status <> 'REVOKED' AND (g.valid_to IS NULL OR g.valid_to > clock_timestamp())))
          ORDER BY u.display_name, u.id",
    )
    .bind(org.as_uuid())
    .bind(hands_over)
    .fetch_all(tx.as_mut())
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, name, sign_in_id)| {
            json!({ "account_id": id, "display_name": name, "sign_in_id": sign_in_id })
        })
        .collect())
}

pub async fn ops(s: &AccessService, p: Principal) -> AccessResult<Value> {
    read_actor(s, &p).await?.require_access(Level::View)?;
    let out = with_org_conn::<_, _, AccessError>(&s.pool, p.org_id, move |tx| {
        Box::pin(async move {
            let mut out = ops_in_tx(tx, p.org_id).await?;
            if p.is_tenant_ops && out["holders"].as_array().is_some_and(|all| all.len() < 2) {
                out["candidates"] =
                    json!(ops_candidates_in_tx(tx, p.org_id, *p.user_id.as_uuid()).await?);
            }
            Ok(out)
        })
    })
    .await?;
    Ok(out)
}

#[derive(Debug, Deserialize)]
pub struct UsageQuery {
    #[serde(default, with = "time::serde::rfc3339::option")]
    before: Option<OffsetDateTime>,
    limit: Option<i64>,
}

pub async fn ops_usage(s: &AccessService, p: Principal, q: UsageQuery) -> AccessResult<Vec<Value>> {
    let actor: Actor = read_actor(s, &p).await?;
    if !actor.may(Domain::Audit, Level::View, &actor.tenant()) {
        return Err(AccessError::access_denied());
    }
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let out = with_org_conn::<_, _, AccessError>(&s.pool, p.org_id, move |tx| {
        Box::pin(async move {
            let rows = sqlx::query(
                "SELECT at, account_id, method, path, session_family_id FROM access_ops_usage
                  WHERE org_id = $1 AND ($2::timestamptz IS NULL OR at < $2)
                  ORDER BY at DESC, id LIMIT $3",
            )
            .bind(p.org_id.as_uuid())
            .bind(q.before)
            .bind(limit)
            .fetch_all(tx.as_mut())
            .await?;
            rows.iter()
                .map(|r| {
                    Ok(json!({
                        "at": rfc3339(r.try_get("at")?)?,
                        "account_id": r.try_get::<Uuid, _>("account_id")?,
                        "method": r.try_get::<String, _>("method")?,
                        "path": r.try_get::<String, _>("path")?,
                        "session_family_id": r.try_get::<Option<Uuid>, _>("session_family_id")?,
                    }))
                })
                .collect::<AccessResult<Vec<_>>>()
        })
    })
    .await?;
    Ok(out)
}
