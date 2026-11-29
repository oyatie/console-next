// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
pub(super) async fn deliver_notifications(
    state: &SupportRestState,
    notifications: &[TicketNotification],
) {
    let Some(notifier) = state.push_notifier.as_ref() else {
        return;
    };
    for notification in notifications {
        if let Err(err) = deliver_one(state, notifier.as_ref(), notification).await {
            // Notification delivery is best-effort; never fail the request on it.
            tracing::warn!(error = %err, "support notification delivery failed");
        }
    }
}

async fn deliver_one(
    state: &SupportRestState,
    notifier: &dyn PushNotifier,
    notification: &TicketNotification,
) -> Result<(), PgSupportError> {
    let tokens = state
        .store
        .active_push_tokens(notification.recipient)
        .await?;
    for token in tokens {
        let data = BTreeMap::from([
            ("type".to_owned(), notification.kind.data_kind().to_owned()),
            ("ticket_id".to_owned(), notification.ticket_id.to_string()),
        ]);
        let message = FcmPushMessage {
            token,
            title: notification.kind.title().to_owned(),
            body: notification.body.clone(),
            data,
            idempotency_key: format!(
                "support:{}:{}:{}",
                notification.ticket_id,
                notification.kind.data_kind(),
                notification.recipient
            ),
        };
        // Best-effort: a single failed send is logged, not propagated.
        if let Err(err) = notifier.send_fcm(message).await {
            tracing::warn!(error = %err, "support FCM push failed");
        }
    }
    Ok(())
}
