// SPDX-License-Identifier: LicenseRef-Proprietary
//! An org-change approval document, its two approvers and the router serving them.
#![allow(dead_code)]
use super::{grants, http, people};
use ::http::StatusCode;
use console_kernel_core::UserId;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

#[allow(dead_code)]
pub async fn document(pool: &PgPool, org: Uuid, maker: UserId, code: &str) -> Uuid {
    let id = sqlx::query_scalar("INSERT INTO org_change_requests (org_id,code,kind,status,target_kind,target_ref,target_label,effective_date,reason,proposal,drafted_by,idempotency_key,request_fingerprint) VALUES ($1,$2,'REORG','IN_APPROVAL','REGION','region','조직 개편',CURRENT_DATE,'변경 검토','[]',$3,$4,repeat('a',64)) RETURNING id")
        .bind(org).bind(code).bind(maker.as_uuid()).bind(Uuid::new_v4().to_string()).fetch_one(pool).await.unwrap();
    sqlx::query("INSERT INTO org_change_approval_steps(org_id,request_id,step_order,role_key) VALUES($1,$2,1,'hr'),($1,$2,2,'executive')")
        .bind(org).bind(id).execute(pool).await.unwrap();
    id
}

#[allow(dead_code)]
pub async fn payroll_run(
    pool: &PgPool,
    org: Uuid,
    submitter: Uuid,
    status: &str,
    label: &str,
) -> Uuid {
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (org_id, id, needs_confirmation, created_change_mode) \
         VALUES ($1, gen_random_uuid(), true, 'MIGRATION') RETURNING id",
    )
    .bind(org)
    .fetch_one(pool)
    .await
    .unwrap();
    let pay_group: Uuid = sqlx::query_scalar(
        "INSERT INTO pay_groups \
         (org_id, id, legal_entity_id, name, pay_date_rule, base_period, variable_period, \
          proration, channel, sensitive, pay_basis_allowed) \
         VALUES ($1, gen_random_uuid(), $2, 'Pay ' || substr(gen_random_uuid()::text, 1, 8), \
                 '{\"day\":\"LAST_DAY\",\"month_offset\":0,\"non_business_day\":\"PREVIOUS\"}', \
                 '{\"start_day\":\"FIRST\",\"month_offset\":0}'::jsonb, \
                 '{\"start_day\":16,\"month_offset\":-1}', \
                 'CALENDAR_DAYS', 'ATTESTATION_ONLY', false, ARRAY['MONTHLY']) \
         RETURNING id",
    )
    .bind(org)
    .bind(entity)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query_scalar(
        "INSERT INTO payroll_draft_runs \
         (org_id, pay_group_id, kind, attribution_month, pay_date, period_start, period_end, \
          variable_period_start, variable_period_end, source_label, status, \
          submitted_by, submitted_at) \
         VALUES ($1, $2, 'REGULAR', DATE '2026-12-01', DATE '2026-12-25', \
                 DATE '2026-12-01', DATE '2026-12-31', DATE '2026-11-16', DATE '2026-12-15', \
                 $3, $4, $5, now() - interval '1 minute') \
         RETURNING id",
    )
    .bind(org)
    .bind(pay_group)
    .bind(label)
    .bind(status)
    .bind(submitter)
    .fetch_one(pool)
    .await
    .unwrap()
}
pub async fn setup(pool: &PgPool) -> (Uuid, UserId, UserId) {
    let (org, maker) = http::tenant(pool, &["SUPER_ADMIN"]).await;
    let checker = http::add_user(pool, org, &["EXECUTIVE"]).await;
    for user in [maker, checker] {
        people::bind_user_to_distinct_person(pool, user).await;
        grants::grant_org_approve(pool, user).await;
    }
    (org, maker, checker)
}

pub async fn ctx(
    pool: &PgPool,
    org: Uuid,
    user: UserId,
    roles: &[&str],
    session: Option<&'static str>,
) -> http::Ctx {
    released(pool, org, user, roles, session, "approvals").await
}

/// The router with `toggles` released (`CONSOLE_RELEASE_TOGGLES`).
pub async fn released(
    pool: &PgPool,
    org: Uuid,
    user: UserId,
    roles: &[&str],
    session: Option<&'static str>,
    toggles: &str,
) -> http::Ctx {
    configured(pool, org, user, roles, session, toggles, None).await
}

/// As [`released`], with one more setting of the application.
pub async fn configured(
    pool: &PgPool,
    org: Uuid,
    user: UserId,
    roles: &[&str],
    session: Option<&'static str>,
    toggles: &str,
    more: Option<(&'static str, &str)>,
) -> http::Ctx {
    let mut ctx = http::ctx(pool, org, user, roles, session).await;
    let keys = http::keys();
    let settings = [
        ("CONSOLE_JWT_PUBLIC_KEY_PEM", keys.1.clone()),
        ("CONSOLE_JWT_ISSUER", "console-platform-auth".into()),
        ("CONSOLE_JWT_AUDIENCE", "console-api".into()),
        ("CONSOLE_RELEASE_TOGGLES", toggles.into()),
        // Passkeys at the soft keys' relying party, so a step-up a test signs verifies.
        ("CONSOLE_JWT_PRIVATE_KEY_PEM", keys.0.clone()),
        ("CONSOLE_WEBAUTHN_RP_ID", "example.com".into()),
        (
            "CONSOLE_WEBAUTHN_RP_ORIGIN",
            "https://auth.example.com".into(),
        ),
    ];
    let more = more.map(|(name, value)| (name, value.to_owned()));
    let config = console_app::AppConfig::from_pairs(settings.into_iter().chain(more)).unwrap();
    ctx.token = http::token(pool, &keys, org, user, roles).await;
    ctx.service = console_app::build_router(
        console_app::AppState::new(
            config,
            console_app::DatabaseDependency::Postgres(
                http::role_pool(pool, "console_rt", session).await,
            ),
        )
        .unwrap(),
    );
    ctx
}

/// One pending APPROVE step on `run`, named to `assigned` or open to the role.
#[allow(dead_code)]
pub async fn payroll_step(pool: &PgPool, org: Uuid, run: Uuid, assigned: Option<Uuid>) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO payroll_run_approval_steps \
         (org_id, run_id, round, step_order, step_kind, role_key, assigned_user_id) \
         VALUES ($1, $2, 1, 1, 'APPROVE', 'payroll_run_manage', $3) RETURNING id",
    )
    .bind(org)
    .bind(run)
    .bind(assigned)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A week-long payroll delegation from `from` to `to`.
#[allow(dead_code)]
pub async fn delegate(pool: &PgPool, org: Uuid, from: Uuid, to: Uuid) {
    sqlx::query(
        "INSERT INTO approval_delegations \
         (org_id, delegator_user_id, delegate_user_id, doc_classes, valid_from, valid_to, reason, created_by) \
         VALUES ($1, $2, $3, NULL, CURRENT_DATE, CURRENT_DATE + 7, 'vacation', $2)",
    )
    .bind(org)
    .bind(from)
    .bind(to)
    .execute(pool)
    .await
    .unwrap();
}

/// The legal entity of the run's pay group.
#[allow(dead_code)]
pub async fn run_entity(pool: &PgPool, run: Uuid) -> Uuid {
    sqlx::query_scalar(
        "SELECT g.legal_entity_id FROM payroll_draft_runs r JOIN pay_groups g ON g.id = r.pay_group_id \
         WHERE r.id = $1",
    )
    .bind(run)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Opens the run's approval document and approves it as it was seen.
#[allow(dead_code)]
pub async fn approve_in_inbox(ctx: &http::Ctx, run: Uuid) -> (StatusCode, Value) {
    let uri = format!("/api/v1/approvals/payroll_run:{run}");
    let (status, doc) = ctx.call("GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{doc}");
    let body =
        json!({ "decision": "APPROVE", "seen_fingerprint": doc["fingerprint"], "opinion": "" });
    ctx.call("POST", &format!("{uri}/decision"), Some(body))
        .await
}

/// The version a run's own screen shows, and names when it decides.
#[allow(dead_code)]
pub async fn run_version(pool: &PgPool, org: Uuid, run: Uuid) -> String {
    let mut tx = pool.begin().await.unwrap();
    console_payroll_adapter_postgres::approval_steps::load_payroll_decision_version_in_tx(
        &mut tx, org, run,
    )
    .await
    .unwrap()
    .unwrap()
}

/// The payroll documents in the reader's pending box.
#[allow(dead_code)]
pub async fn pending_payroll(ctx: &http::Ctx) -> Vec<String> {
    let (status, body) = ctx
        .call("GET", "/api/v1/approvals?box=pending&source=payroll", None)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect()
}
