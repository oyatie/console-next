// SPDX-License-Identifier: LicenseRef-Proprietary
//! One inbox item's activity (`/api/v1/me/action-inbox/items/{id}/activity`):
//! what happened to the item's own record, newest first. The item is resolved
//! through the caller's own inbox read (the list handler, so every source and
//! its authorization apply): another person's item, an unknown one and a
//! malformed id answer one 404. Rows carry who, what and when only, never the
//! audit snapshots, and only events on the request or case the item is about,
//! never on the person behind it.
use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use console_action_inbox_application::SnoozeMode;
use console_kernel_core::KernelError;
use console_platform_authz::Principal;
use serde::Serialize;
use time::OffsetDateTime;

use super::{ActionInboxState, error::InboxError};

const LIMIT: i64 = 50;
/// At 200 items a page, an item further than 2 000 rows down is treated as not found.
const MAX_PAGES: usize = 10;

/// The audit target types that are the item's own record, by the kind of its first link. A link kind with no
/// entry (a person, an account, a screen) serves no events: its audit trail is not the item's.
fn record_types(link_kind: &str) -> &'static [&'static str] {
    match link_kind {
        "change_request" => &["change_request"],
        "org_change" => &["org_change_request"],
        "period_lock" => &["period_lock"],
        "access" => &["access_grants"],
        "exit_case" => &["employee_exit_case"],
        "todo" => &["todo"],
        "my_leave" => &["leave_request"],
        _ => &[],
    }
}

#[derive(Debug, Serialize)]
pub(super) struct Activity {
    verb: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    actor_name: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    occurred_at: OffsetDateTime,
}

#[derive(Debug, Serialize)]
pub(super) struct ActivityPage {
    items: Vec<Activity>,
}

/// The verb of an audit action code (`change_request.decide`, `period_lock.unlock_request`,
/// `org_change.apply.op`): the last known word after the domain prefix, else `other`.
fn verb(action: &str) -> &'static str {
    match action {
        "leave_request.create" => return "submit",
        "leave_request.other_days_ask" => return "ask_other_days",
        "leave_request.other_days_keep" => return "keep_days",
        _ => {}
    }
    for segment in action
        .split('.')
        .skip(1)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        for word in segment.rsplit('_') {
            let known = match word {
                "create" => "create",
                "submit" | "request" => "submit",
                "approve" => "approve",
                "reject" | "decline" => "reject",
                "decide" => "decide",
                "apply" => "apply",
                "withdraw" => "withdraw",
                "cancel" => "cancel",
                "update" => "update",
                "confirm" | "notice" => "confirm",
                "return" => "return",
                _ => continue,
            };
            return known;
        }
    }
    "other"
}

/// Whether a reader of an org-change item must not learn its other participants: a reader
/// confined to its grants may only when they read org changes over the whole tenant, as the
/// inbox and the approval document decide it. A built-in role reads every participant.
pub(super) async fn concealed(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    principal: &Principal,
    link_kind: &str,
) -> bool {
    link_kind == "org_change"
        && console_orgchange_rest::confined(principal)
        && !console_orgchange_adapter_postgres::reads_tenant_in_tx(
            tx,
            principal.org_id,
            principal.user_id,
        )
        .await
}

pub(super) enum Resolved {
    Found(serde_json::Value),
    Missing,
    Unavailable,
}

/// The item as the list serves it when it is in my inbox now, snoozed or not. Pages through the same read as the
/// list, stopping at the item or after a bounded scan; a miss while a source was unavailable is not a 404.
/// `log_access` writes the rows read to the personnel access log, as the list does.
pub(super) async fn resolve(
    state: &ActionInboxState,
    principal: &Principal,
    id: &str,
    log_access: bool,
) -> Result<Resolved, InboxError> {
    let mut cursor = None;
    let mut unavailable = false;
    for _ in 0..MAX_PAGES {
        let Json(mut page) = super::read(
            state.clone(),
            principal.clone(),
            super::ActionInboxQuery {
                limit: Some(200),
                cursor,
                ..Default::default()
            },
            SnoozeMode::Include,
            log_access,
        )
        .await?;
        unavailable |= page["unavailable"]
            .as_array()
            .is_some_and(|sources| !sources.is_empty());
        if let Some(item) = page["items"]
            .as_array_mut()
            .into_iter()
            .flatten()
            .find(|item| item["id"] == id)
        {
            return Ok(Resolved::Found(item.take()));
        }
        match page["next_cursor"].as_str() {
            Some(next) => cursor = Some(next.to_owned()),
            None => break,
        }
    }
    Ok(if unavailable {
        Resolved::Unavailable
    } else {
        Resolved::Missing
    })
}

pub(super) async fn list(
    State(state): State<ActionInboxState>,
    Extension(principal): Extension<Principal>,
    Path(id): Path<String>,
) -> Result<Json<ActivityPage>, InboxError> {
    let (link_kind, record) = match resolve(&state, &principal, &id, true).await? {
        Resolved::Found(item) => {
            let field = |name: &str| {
                item["links"][0][name]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned()
            };
            let (kind, id) = (field("kind"), field("id"));
            // Leave to decide is linked by its approval document, which is the request itself.
            match id.strip_prefix("leave:") {
                Some(request) => ("my_leave".to_owned(), request.to_owned()),
                None => (kind, id),
            }
        }
        Resolved::Missing => {
            return Err(KernelError::not_found("no such inbox item")
                .with_code("inbox_item_not_found")
                .into());
        }
        Resolved::Unavailable => {
            return Err(KernelError::unavailable("inbox sources unavailable").into());
        }
    };
    let types: Vec<String> = record_types(&link_kind)
        .iter()
        .map(|t| (*t).to_owned())
        .collect();
    if types.is_empty() || record.is_empty() {
        return Ok(Json(ActivityPage { items: Vec::new() }));
    }
    let (org, viewer, reader) = (principal.org_id, principal.user_id, principal.clone());
    let rows: Vec<(String, OffsetDateTime, Option<String>)> =
        console_platform_db::with_org_conn::<_, _, console_platform_db::DbError>(&state.pool, org, move |tx| {
            Box::pin(async move {
                let conceal = concealed(tx, &reader, &link_kind).await;
                // An org change's decisions are audited on its approval steps; they belong to the request.
                let rows: Vec<(String, OffsetDateTime, Option<String>, Option<uuid::Uuid>)> = sqlx::query_as(
                    "SELECT a.action, a.occurred_at, p.display_name, a.actor FROM ordinary_audit_events a \
                     LEFT JOIN person_accounts_current p ON p.org_id = a.org_id AND p.id = a.actor \
                     WHERE a.org_id = $1 AND ((a.target_type = ANY($2) AND a.target_id = $3) \
                        OR ($4 AND a.target_type = 'org_change_approval_step' AND a.target_id IN \
                            (SELECT s.id::text FROM org_change_approval_steps s WHERE s.org_id = $1 AND s.request_id::text = $3))) \
                     ORDER BY a.occurred_at DESC, a.id DESC LIMIT $5",
                )
                .bind(org.as_uuid())
                .bind(&types)
                .bind(&record)
                .bind(link_kind == "org_change")
                .bind(LIMIT)
                .fetch_all(tx.as_mut())
                .await?;
                Ok(rows
                    .into_iter()
                    .map(|(action, at, name, actor)| {
                        let shown = !conceal || actor == Some(*viewer.as_uuid());
                        (action, at, name.filter(|_| shown))
                    })
                    .collect())
            })
        })
        .await
        .map_err(|error| KernelError::internal(format!("activity read: {error:?}")))?;
    Ok(Json(ActivityPage {
        items: rows
            .into_iter()
            .map(|(action, occurred_at, actor_name)| Activity {
                verb: verb(&action),
                actor_name,
                occurred_at,
            })
            .collect(),
    }))
}

#[cfg(test)]
mod tests {
    use super::{record_types, verb};

    #[test]
    fn verbs_come_from_the_codes_sources_write() {
        for (action, want) in [
            ("change_request.create", "create"),
            ("change_request.decide", "decide"),
            ("change_request.something_new", "other"),
            ("org_change.submit", "submit"),
            ("org_change.step.decide", "decide"),
            ("org_change.apply.op", "apply"),
            ("period_lock.unlock_request", "submit"),
            ("period_lock.unlock_approve", "approve"),
            ("period_lock.unlock_reject", "reject"),
            ("access.grant.notice", "confirm"),
            ("leave_request.create", "submit"),
            ("leave_request.other_days_ask", "ask_other_days"),
            ("leave_request.other_days_keep", "keep_days"),
            ("employee.exit.report", "other"),
            ("", "other"),
        ] {
            assert_eq!(verb(action), want, "{action}");
        }
    }

    #[test]
    fn a_to_do_request_serves_its_own_events_and_names_a_return() {
        assert_eq!(record_types("todo"), ["todo"]);
        assert_eq!(verb("todo.request"), "submit");
        assert_eq!(verb("todo.return"), "return");
        assert_eq!(verb("todo.withdraw"), "withdraw");
    }

    #[test]
    fn a_person_or_account_link_serves_no_events() {
        for kind in ["employee", "account", "setup", "statutory", ""] {
            assert!(record_types(kind).is_empty(), "{kind}");
        }
    }
}
