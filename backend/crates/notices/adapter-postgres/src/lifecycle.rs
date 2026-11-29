// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_kernel_core::{Timestamp, TraceContext};
use console_notices_application::{ChangeNotice, NoticeChange};

impl PgNoticeStore {
    pub(super) async fn notify_publication(
        &self,
        notice_uuid: Uuid,
        actor: UserId,
        title: String,
        alerts: Vec<NotificationCreatedNotification>,
        notify_trace: TraceContext,
        occurred_at: Timestamp,
    ) {
        if let Some(sink) = &self.notification_sink {
            let link = NotificationLink::Object {
                kind: "notice".to_owned(),
                id: notice_uuid.to_string(),
            };
            for alert in alerts {
                let recipient = alert.recipient_user_id;
                sink.after_commit(
                    alert,
                    EmitNotificationCommand {
                        actor: Some(actor),
                        recipient,
                        category: NOTICE_CATEGORY.to_owned(),
                        kind: "info".to_owned(),
                        text: title.clone(),
                        link: link.clone(),
                        dedup_key: Some(format!("notice-publish-{notice_uuid}-{recipient}")),
                        trace: notify_trace.clone(),
                        occurred_at,
                    },
                )
                .await;
            }
        }
    }
}

impl PgNoticeStore {
    pub async fn change(&self, command: ChangeNotice) -> Result<NoticeSummary, PgNoticeError> {
        let reason = command.reason.trim();
        if reason.is_empty() || reason.chars().count() > 1000 {
            return Err(KernelError::validation(
                "notice change requires a reason of at most 1000 characters",
            )
            .into());
        }
        let org = current_org().map_err(KernelError::from)?;
        let source = *command.id.as_uuid();
        let actor = *command.actor.as_uuid();
        let trace = command.trace;
        let occurred_at = command.occurred_at;
        let (terminal, required, action, correction) = match command.action {
            NoticeChange::Withdraw => ("withdrawn", "published", "notice.withdraw", None),
            NoticeChange::Discard => ("discarded", "draft", "notice.discard", None),
            NoticeChange::Correct { title, body } => (
                "superseded",
                "published",
                "notice.supersede",
                Some((
                    NoticeTitle::new(title)?.into_string(),
                    NoticeBody::new(body)?.into_string(),
                )),
            ),
        };
        let reason = reason.to_owned();
        let successor_event_trace = trace.clone();
        let event = notice_audit_event(
            action,
            Some(command.actor),
            command.id,
            trace.clone(),
            occurred_at,
        )?
        .with_org(org);
        let (summary, recipients) = with_audits::<_, _, PgNoticeError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let current: (String, Timestamp, String, String) = sqlx::query_as(
                            "SELECT COALESCE(terminal_status,status),updated_at,title,body FROM notices WHERE id=$1 FOR UPDATE"
                        ).bind(source).fetch_optional(tx.as_mut()).await?.ok_or_else(|| KernelError::not_found("notice not found"))?;
                if current.0 != required || current.1 != command.expected_updated_at {
                    return Err(KernelError::conflict("notice changed since it was read").into());
                }
                if correction
                    .as_ref()
                    .is_some_and(|(title, body)| *title == current.2 && *body == current.3)
                {
                    return Err(KernelError::validation("a correction requires changed notice content").into());
                }
                sqlx::query("UPDATE notices SET terminal_status=$2, terminal_reason=$3, updated_at=GREATEST($4,updated_at+interval '1 microsecond') WHERE id=$1")
                            .bind(source).bind(terminal).bind(&reason).bind(occurred_at).execute(tx.as_mut()).await?;
                let Some((title, body)) = correction else {
                    return Ok((
                        (
                            require_summary(tx.as_mut(), actor, source, true).await?,
                            Vec::new(),
                        ),
                        vec![event],
                    ));
                };
                let successor = NoticeId::new();
                let new_id = *successor.as_uuid();
                let code = issue_code(tx, org, "notification").await?;
                sqlx::query("INSERT INTO notices(id,org_id,author_user_id,code,title,body,status,published_at,created_at,updated_at,category,audience_scope,predecessor_id,correction_reason)
                            SELECT $2,org_id,$3,$4,$5,$6,'published',$7,$7,$7,category,audience_scope,id,$8 FROM notices WHERE id=$1")
                            .bind(source).bind(new_id).bind(actor).bind(code).bind(title).bind(body).bind(occurred_at).bind(reason).execute(tx.as_mut()).await?;
                sqlx::query(
                    "INSERT INTO notice_audience_branches (org_id,notice_id,branch_id)
                            SELECT org_id,$2,branch_id FROM notice_audience_branches WHERE notice_id=$1",
                )
                .bind(source)
                .bind(new_id)
                .execute(tx.as_mut())
                .await?;
                let recipients: Vec<Uuid> = sqlx::query_scalar("INSERT INTO notice_receipts (org_id,notice_id,recipient_user_id)
                            SELECT r.org_id,$2,r.recipient_user_id FROM notice_receipts r WHERE r.notice_id=$1 RETURNING recipient_user_id")
                            .bind(source).bind(new_id).fetch_all(tx.as_mut()).await?;
                if recipients.is_empty() {
                    return Err(KernelError::validation("source notice has no recorded recipients").into());
                }
                let published = notice_audit_event(
                    "notice.correct",
                    Some(command.actor),
                    successor,
                    successor_event_trace.clone(),
                    occurred_at,
                )?
                .with_org(org);
                let delivered = notice_audit_event(
                    "notice.publish_recipients",
                    Some(command.actor),
                    successor,
                    successor_event_trace.clone(),
                    occurred_at,
                )?
                .with_org(org);
                let summary = require_summary(tx.as_mut(), actor, new_id, true).await?;
                let (alerts, mut events) = insert_publication_alerts(
                    tx.as_mut(),
                    PublicationAlerts {
                        org,
                        notice: successor,
                        publisher: command.actor,
                        title: &summary.title,
                        recipients: &recipients,
                        trace: successor_event_trace,
                        occurred_at,
                    },
                )
                .await
                .map_err(KernelError::from)?;
                events.extend([event, published, delivered]);
                Ok(((summary, alerts), events))
            })
        }).await?;
        if !recipients.is_empty() {
            self.notify_publication(
                *summary.id.as_uuid(),
                command.actor,
                summary.title.clone(),
                recipients,
                trace,
                occurred_at,
            )
            .await;
        }
        Ok(summary)
    }
}
