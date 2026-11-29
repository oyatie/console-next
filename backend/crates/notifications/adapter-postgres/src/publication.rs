// SPDX-License-Identifier: LicenseRef-Proprietary
//! Notice publication and its in-app alerts share a PostgreSQL transaction.
use super::*;
use console_notifications_application::publication::{
    NOTICE_CATEGORY, PublicationAlerts, PublicationFuture, PublicationSink,
};

impl PublicationSink<sqlx::PgConnection> for PgNotificationStore {
    fn insert_publication_alerts<'a>(
        &self,
        db: &'a mut sqlx::PgConnection,
        publication: PublicationAlerts<'a>,
    ) -> PublicationFuture<'a> {
        Box::pin(async move {
            insert_publication_alerts(db, publication)
                .await
                .map_err(KernelError::from)
        })
    }
}

/// The owner transaction commits the returned audit events together with the inserted alerts.
/// Only unmuted alerts are returned for the optional realtime signal after commit.
async fn insert_publication_alerts(
    db: &mut sqlx::PgConnection,
    publication: PublicationAlerts<'_>,
) -> Result<(Vec<NotificationCreatedNotification>, Vec<AuditEvent>), PgNotificationError> {
    let sql = sqlx::AssertSqlSafe(format!(
        "INSERT INTO notifications(org_id,recipient_user_id,category,kind,body,link,dedup_key)
         SELECT $1,recipient,$2,'info',$3,jsonb_build_object('type','object','kind','notice','id',$4::uuid::text),
                'notice-publish-'||$4::uuid::text||'-'||recipient::text
         FROM unnest($5::uuid[]) AS recipient
         ON CONFLICT (org_id,recipient_user_id,dedup_key) WHERE dedup_key IS NOT NULL DO NOTHING
         RETURNING id,recipient_user_id,{MUTED_PREDICATE_SQL} AS muted"
    ));
    let rows = sqlx::query(sql)
        .bind(publication.org.as_uuid())
        .bind(NOTICE_CATEGORY)
        .bind(publication.title)
        .bind(publication.notice.as_uuid())
        .bind(publication.recipients)
        .fetch_all(db)
        .await?;
    let mut live = Vec::new();
    let mut audit = Vec::with_capacity(rows.len());
    for row in rows {
        let notification_id = NotificationId::from_uuid(row.try_get("id")?);
        let recipient_user_id = UserId::from_uuid(row.try_get("recipient_user_id")?);
        audit.push(
            notification_audit_event(
                "notification.emit",
                Some(publication.publisher),
                notification_id,
                publication.trace.clone(),
                publication.occurred_at,
            )?
            .with_org(publication.org),
        );
        if !row.try_get::<bool, _>("muted")? {
            live.push(NotificationCreatedNotification {
                notification_id,
                recipient_user_id,
            });
        }
    }
    Ok((live, audit))
}

impl NotificationSink for PgNotificationStore {
    fn after_commit(
        &self,
        notification: NotificationCreatedNotification,
        _command: EmitNotificationCommand,
    ) -> console_notifications_application::NotificationNotifyFuture<'_> {
        Box::pin(async move {
            if let Some(notifier) = &self.notifier {
                notifier.notification_created(notification).await;
            }
        })
    }

    fn emit(&self, command: EmitNotificationCommand) -> EmitNotificationFuture<'_> {
        Box::pin(async move {
            self.emit_notification(command)
                .await
                .map_err(KernelError::from)
        })
    }
}
