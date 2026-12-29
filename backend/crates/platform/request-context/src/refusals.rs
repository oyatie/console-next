//! Negative command/read evidence without retaining attempted input values.
use console_kernel_core::{
    AuditAction, AuditCommandContext, AuditEvent, AuditOutcome, TraceContext,
};
use console_platform_authz::{AccountReach, Principal, account_reach_tx, account_scope};
use console_platform_db::DbError;
use sqlx::PgPool;
use uuid::Uuid;
pub async fn record_refusal(
    pool: &PgPool,
    p: &Principal,
    code: &str,
    command: Option<Uuid>,
) -> Result<(), DbError> {
    let transport = super::current_audit_context();
    let mut context = console_platform_db::command_context::current()
        .unwrap_or_else(|| AuditCommandContext::for_actor(Some(p.user_id)));
    context.command_id = command;
    context.outcome = AuditOutcome::Denied;
    let event = AuditEvent::new(
        Some(p.user_id),
        AuditAction::new("command.refused")
            .map_err(|e| DbError::Sqlx(sqlx::Error::Protocol(e.to_string())))?,
        "command_outcome",
        command.map_or_else(|| "lookup".into(), |id| id.to_string()),
        transport
            .as_ref()
            .map_or_else(TraceContext::generate, |t| t.trace.clone()),
        time::OffsetDateTime::now_utc(),
    )
    .with_org(p.org_id)
    .with_command_context(context)
    .with_snapshots(None, Some(serde_json::json!({"refusal_code":code})));
    let event = transport.map_or(event.clone(), |t| event.with_request_context(t.request));
    console_platform_db::with_org_conn(pool, p.org_id, move |tx| {
        Box::pin(async move { console_platform_db::insert_audit_event(tx, &event).await })
    })
    .await
}

/// Code and message for [`AccountReach::Shared`]: whoever may open the login hears why nothing more is possible.
pub const WORKS_ELSEWHERE: (&str, &str) = (
    "works_elsewhere_too",
    "this person also works where you do not manage logins",
);

/// How far the caller reaches to the login `account`. An `attempt` on one the caller does not manage is written down
/// with the login it was aimed at. [`AccountReach::Outside`] must be answered like an unknown login.
pub async fn reach_login(
    pool: &PgPool,
    p: &Principal,
    account: Uuid,
    attempt: &'static str,
) -> Result<AccountReach, DbError> {
    let (org, scope) = (p.org_id, account_scope(p));
    let mut context = console_platform_db::command_context::current()
        .unwrap_or_else(|| AuditCommandContext::for_actor(Some(p.user_id)));
    context.outcome = AuditOutcome::Denied;
    let event = AuditEvent::new(
        Some(p.user_id),
        AuditAction::new("user.login.refused")
            .map_err(|e| DbError::Sqlx(sqlx::Error::Protocol(e.to_string())))?,
        "user",
        account.to_string(),
        TraceContext::generate(),
        time::OffsetDateTime::now_utc(),
    )
    .with_org(org)
    .with_command_context(context);
    console_platform_db::with_org_conn(pool, org, move |tx| {
        Box::pin(async move {
            let reach = account_reach_tx(tx, org, &scope, account)
                .await
                .map_err(|e| DbError::Sqlx(sqlx::Error::Protocol(e.message)))?;
            let refusal_code = match reach {
                AccountReach::Managed => return Ok(reach),
                AccountReach::Shared => WORKS_ELSEWHERE.0,
                AccountReach::Outside => "outside_account_scope",
            };
            let after = serde_json::json!({ "attempt": attempt, "refusal_code": refusal_code });
            console_platform_db::insert_audit_event(tx, &event.with_snapshots(None, Some(after)))
                .await?;
            Ok(reach)
        })
    })
    .await
}
