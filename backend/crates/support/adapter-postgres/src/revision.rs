// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_support_application::revision::{
    CorrectComment, ReclassifyTicket, RevisionActor, RevisionPage, TicketRevision,
};

// Historical declines produce a comment and acceptance with the same ticket, actor and clock.
// Keeping that evidence immutable also protects records created before comment corrections existed.
pub(super) const COMMENT_SELECT: &str = "
SELECT c.id,c.ticket_id,c.author_user_id,COALESCE(r.body,c.body) AS body,c.is_internal_note,c.created_at,
       u.display_name AS author_name,COALESCE(r.revision,0) AS revision,
       (c.author_user_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM support_disposition_receipts d
            WHERE d.org_id=c.org_id AND d.ticket_id=c.ticket_id AND d.disposition='SUPPORT_REDACT_CONTENT') AND NOT EXISTS (
         SELECT 1 FROM support_ticket_acceptances a WHERE a.org_id=c.org_id AND a.ticket_id=c.ticket_id
           AND a.recorded_by_user_id=c.author_user_id AND a.occurred_at=c.created_at
           AND a.kind='CUSTOMER_DECLINED')) AS staff_authored
FROM support_ticket_comments c LEFT JOIN person_accounts_current u ON u.org_id=c.org_id AND u.id=c.author_user_id
LEFT JOIN LATERAL (SELECT v.body,v.revision FROM support_comment_corrections v
 WHERE v.org_id=c.org_id AND v.comment_id=c.id ORDER BY v.revision DESC LIMIT 1) r ON TRUE";
const INSERT_CLASSIFICATION: &str = "INSERT INTO support_ticket_classifications(org_id,ticket_id,revision,actor_id,occurred_at,reason,old_category,new_category,old_priority,new_priority,old_due_at,new_due_at)
                SELECT $1,$2,COALESCE(MAX(revision),0)+1,$3,$4,$5,$6,$7,$8,$9,$10,$11 FROM support_ticket_classifications WHERE ticket_id=$2 RETURNING revision";

const APPLY_CLASSIFICATION: &str = "UPDATE support_tickets SET category=$2,priority=$3,due_at=$4,updated_at=GREATEST($5,updated_at+interval '1 microsecond') WHERE id=$1";

const INSERT_CORRECTION: &str = "INSERT INTO support_comment_corrections(org_id,ticket_id,comment_id,revision,actor_id,occurred_at,reason,body) VALUES($1,$2,$3,$4,$5,$6,$7,$8)";

const TOUCH_TICKET: &str = "UPDATE support_tickets SET updated_at=GREATEST($2,updated_at+interval '1 microsecond') WHERE id=$1";

const HISTORY: &str = "SELECT v.*,u.display_name AS actor_name FROM (
                SELECT 'classification' AS kind,a.ticket_id AS subject,a.revision,a.org_id,a.actor_id,a.occurred_at,a.reason,a.old_category,a.new_category,a.old_priority,a.new_priority,a.old_due_at,a.new_due_at,NULL::text AS original_body,NULL::text AS corrected_body
                FROM support_ticket_classifications a WHERE a.ticket_id=$1
                UNION ALL SELECT 'comment',r.comment_id,r.revision,r.org_id,r.actor_id,r.occurred_at,r.reason,NULL,NULL,NULL,NULL,NULL,NULL,COALESCE(p.body,c.body),r.body
                FROM support_comment_corrections r JOIN support_ticket_comments c ON c.org_id=r.org_id AND c.id=r.comment_id
                LEFT JOIN support_comment_corrections p ON p.org_id=r.org_id AND p.comment_id=r.comment_id AND p.revision=r.revision-1 WHERE r.ticket_id=$1
                ) v LEFT JOIN person_accounts_current u ON u.org_id=v.org_id AND u.id=v.actor_id ORDER BY v.occurred_at DESC,v.kind,v.subject,v.revision DESC LIMIT 26 OFFSET $2";

fn reason(text: &str) -> Result<&str, PgSupportError> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > 1000 {
        return Err(KernelError::validation("a reason of 1 to 1000 characters is required").into());
    }
    Ok(text)
}

impl PgSupportStore {
    // console-gate: state-changing-handler
    pub async fn reclassify_ticket(
        &self,
        actor: RevisionActor,
        command: ReclassifyTicket,
    ) -> Result<(), PgSupportError> {
        let org = current_org().map_err(KernelError::from)?;
        let reason = reason(&command.reason)?.to_owned();
        let sla = self.sla;
        with_audits::<_, _, PgSupportError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let ticket = lock_ticket_tx(tx, actor.ticket_id).await?;
                if matches!(ticket.status, TicketStatus::Resolved | TicketStatus::Closed) {
                    return Err(
                        KernelError::conflict("reopen the ticket before reclassifying it").into(),
                    );
                }
                let before = fetch_summary_tx(tx, actor.ticket_id).await?;
                if before.updated_at != command.expected_updated_at {
                    return Err(KernelError::conflict("ticket changed since it was read").into());
                }
                if before.category == command.category && before.priority == command.priority {
                    return Err(
                        KernelError::validation("choose a different category or priority").into(),
                    );
                }
                let due = if before.priority == command.priority {
                    before.due_at
                } else {
                    Some(sla.due_at(command.priority, before.created_at)?)
                };
                let revision: i64 = sqlx::query_scalar(INSERT_CLASSIFICATION)
                    .bind(org.as_uuid())
                    .bind(actor.ticket_id.as_uuid())
                    .bind(actor.actor.as_uuid())
                    .bind(actor.now)
                    .bind(reason)
                    .bind(before.category.as_db_str())
                    .bind(command.category.as_db_str())
                    .bind(before.priority.as_db_str())
                    .bind(command.priority.as_db_str())
                    .bind(before.due_at)
                    .bind(due)
                    .fetch_one(tx.as_mut())
                    .await?;
                sqlx::query(APPLY_CLASSIFICATION)
                    .bind(actor.ticket_id.as_uuid())
                    .bind(command.category.as_db_str())
                    .bind(command.priority.as_db_str())
                    .bind(due)
                    .bind(actor.now)
                    .execute(tx.as_mut())
                    .await?;
                let event = support_audit_event(
                    "support.ticket.reclassify",
                    Some(actor.actor),
                    ticket.branch_id,
                    "support_ticket",
                    actor.ticket_id,
                    actor.trace,
                    actor.now,
                )?
                .with_snapshots(None, Some(serde_json::json!({"revision":revision})))
                .with_org(org);
                Ok(((), vec![event]))
            })
        })
        .await
    }
    // console-gate: state-changing-handler
    pub async fn correct_comment(
        &self,
        actor: RevisionActor,
        command: CorrectComment,
    ) -> Result<(), PgSupportError> {
        let org = current_org().map_err(KernelError::from)?;
        let reason = reason(&command.reason)?.to_owned();
        let body = command.body.trim().to_owned();
        if command.expected_revision < 0 || body.is_empty() || body.chars().count() > 8000 {
            return Err(KernelError::validation(
                "a valid revision and a comment of 1 to 8000 characters are required",
            )
            .into());
        }
        with_audits::<_, _, PgSupportError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let ticket = lock_ticket_tx(tx, actor.ticket_id).await?;
                ensure_author_visible_to_ticket(tx, actor.actor, &ticket).await?;
                let row = sqlx::query(sqlx::AssertSqlSafe(format!(
                    "{COMMENT_SELECT} WHERE c.id=$1 AND c.ticket_id=$2"
                )))
                .bind(command.comment_id.as_uuid())
                .bind(actor.ticket_id.as_uuid())
                .fetch_optional(tx.as_mut())
                .await?
                .ok_or_else(|| KernelError::not_found("comment not found"))?;
                if !row.try_get::<bool, _>("staff_authored")?
                    || row.try_get::<Option<uuid::Uuid>, _>("author_user_id")?
                        != Some(*actor.actor.as_uuid())
                {
                    return Err(KernelError::forbidden(
                        "only the original staff author may correct this comment",
                    )
                    .into());
                }
                let current: i64 = row.try_get("revision")?;
                if current != command.expected_revision {
                    return Err(KernelError::conflict("comment changed since it was read").into());
                }
                if body == row.try_get::<String, _>("body")? {
                    return Err(KernelError::validation("the corrected comment must change").into());
                }
                let revision = current
                    .checked_add(1)
                    .ok_or_else(|| KernelError::conflict("comment revision exhausted"))?;
                sqlx::query(INSERT_CORRECTION)
                    .bind(org.as_uuid())
                    .bind(actor.ticket_id.as_uuid())
                    .bind(command.comment_id.as_uuid())
                    .bind(revision)
                    .bind(actor.actor.as_uuid())
                    .bind(actor.now)
                    .bind(reason)
                    .bind(body)
                    .execute(tx.as_mut())
                    .await?;
                sqlx::query(TOUCH_TICKET)
                    .bind(actor.ticket_id.as_uuid())
                    .bind(actor.now)
                    .execute(tx.as_mut())
                    .await?;
                let event = support_audit_event(
                    "support.comment.correct",
                    Some(actor.actor),
                    ticket.branch_id,
                    "support_ticket_comment",
                    command.comment_id,
                    actor.trace,
                    actor.now,
                )?
                .with_snapshots(
                    None,
                    Some(serde_json::json!({"ticket_id":actor.ticket_id,"revision":revision})),
                )
                .with_org(org);
                Ok(((), vec![event]))
            })
        })
        .await
    }
    pub async fn revision_history(
        &self,
        ticket_id: SupportTicketId,
        offset: i64,
    ) -> Result<RevisionPage, PgSupportError> {
        if offset < 0 {
            return Err(KernelError::validation("invalid revision offset").into());
        }
        let org = current_org().map_err(KernelError::from)?;
        let mut items = with_org_conn::<_, _, PgSupportError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let rows = sqlx::query(HISTORY)
                    .bind(ticket_id.as_uuid())
                    .bind(offset)
                    .fetch_all(tx.as_mut())
                    .await?;
                rows.iter()
                    .map(|r| {
                        Ok(TicketRevision {
                            kind: r.try_get("kind")?,
                            revision: r.try_get("revision")?,
                            actor_name: r.try_get("actor_name")?,
                            reason: r.try_get("reason")?,
                            occurred_at: r.try_get("occurred_at")?,
                            old_category: r.try_get("old_category")?,
                            new_category: r.try_get("new_category")?,
                            old_priority: r.try_get("old_priority")?,
                            new_priority: r.try_get("new_priority")?,
                            old_due_at: r.try_get("old_due_at")?,
                            new_due_at: r.try_get("new_due_at")?,
                            original_body: r.try_get("original_body")?,
                            corrected_body: r.try_get("corrected_body")?,
                        })
                    })
                    .collect::<Result<Vec<_>, PgSupportError>>()
            })
        })
        .await?;
        let next_offset = (items.len() > 25).then_some(offset.saturating_add(25));
        items.truncate(25);
        Ok(RevisionPage { items, next_offset })
    }
}
