// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Mutes stored before some notices became impossible to mute, read as `console_rt`.
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use console_kernel_core::{OrgId, TraceContext};
use console_notifications_adapter_postgres::PgNotificationStore;
use console_notifications_application::{
    EmitNotificationCommand, ListNotificationObjectGroupsQuery, ListNotificationPoliciesQuery,
    ListNotificationsQuery, NotificationCountsSummaryQuery, NotificationCreatedNotification,
    NotificationNotifier, NotificationNotifyFuture, UnreadNotificationCountQuery,
};
use console_notifications_domain::NotificationLink;
use console_platform_test_support::{runtime_role_pool, seed_active_user};
use sqlx::PgPool;
use time::OffsetDateTime;

/// Counts the live signals.
#[derive(Default)]
struct RecordingNotifier(AtomicUsize);

impl NotificationNotifier for RecordingNotifier {
    fn notification_created(
        &self,
        _: NotificationCreatedNotification,
    ) -> NotificationNotifyFuture<'_> {
        self.0.fetch_add(1, Relaxed);
        Box::pin(async {})
    }
}

/// A mute kept from before the rule hides ordinary notices only: security and administration
/// notices still count, still signal and read as unmuted, and the person's policy rows stay as
/// they were. A muted notice is stored and listed like any other.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn stored_mutes_never_hide_a_security_notice_as_runtime_role(owner_pool: PgPool) {
    let rt_pool = runtime_role_pool(&owner_pool).await;
    let org = OrgId::one();
    let screen = |name: &str| NotificationLink::Screen {
        screen: name.to_owned(),
    };
    let object = |kind: &str| NotificationLink::Object {
        kind: kind.to_owned(),
        id: "1".to_owned(),
    };
    let security = [
        ("tenant.ops_recovery", screen("account")),
        ("employee.bank_account", screen("account")),
        ("account_link", object("employee")),
        ("tenant.domain.change", screen("settings/company-domain")),
        ("tenant.go_live", screen("settings/audit")),
        ("payroll.bank_account", object("payroll_run")),
        ("org_change.sole_holder", object("org_change")),
        ("added.later", screen("added-later")),
    ];
    // One shares its source with a security notice: muting that source still hides this one.
    let ordinary = [
        ("platform.request.update", screen("platform-requests")),
        ("org_change.withdrawn", object("org_change")),
        ("platform.request.update", screen("account")),
    ];
    for scope in ["all", "category", "object"] {
        let user = seed_active_user(&owner_pool, *org.as_uuid(), "ADMIN", scope).await;
        for (category, link) in security.iter().chain(&ordinary) {
            sqlx::query(
                "INSERT INTO notification_policies (org_id, user_id, scope, category, link) \
                 VALUES ($1, $2, $3, CASE WHEN $3 = 'category' THEN $4 END, \
                         CASE WHEN $3 = 'object' THEN $5::jsonb END) ON CONFLICT DO NOTHING",
            )
            .bind(org.as_uuid())
            .bind(user.as_uuid())
            .bind(scope)
            .bind(category)
            .bind(serde_json::to_value(link).unwrap())
            .execute(&owner_pool)
            .await
            .unwrap();
        }
        let notifier = Arc::new(RecordingNotifier::default());
        let store = PgNotificationStore::new(rt_pool.clone()).with_notifier(notifier.clone());
        console_platform_request_context::scope_org(org, async {
            let policies = ListNotificationPoliciesQuery { recipient: user };
            let before = store.list_policies(policies).await.unwrap();
            for (muted, notices) in [(false, &security[..]), (true, &ordinary[..])] {
                for (category, link) in notices {
                    let command = EmitNotificationCommand {
                        actor: None,
                        recipient: user,
                        category: (*category).to_owned(),
                        kind: "info".to_owned(),
                        text: "Notice".to_owned(),
                        link: link.clone(),
                        dedup_key: None,
                        trace: TraceContext::generate(),
                        occurred_at: OffsetDateTime::now_utc(),
                    };
                    let calls = notifier.0.load(Relaxed);
                    let row = store.emit_notification(command).await.unwrap();
                    assert_eq!(row.muted, muted, "{scope}: {category}");
                    let signalled = notifier.0.load(Relaxed) - calls;
                    assert_eq!(signalled, usize::from(!muted), "{scope}: {category}");
                }
            }
            let alerting = security.len() as i64;
            assert_eq!(
                store
                    .unread_count(UnreadNotificationCountQuery { recipient: user })
                    .await
                    .unwrap(),
                alerting
            );
            let counts = NotificationCountsSummaryQuery { recipient: user };
            let counts = store.summary(counts).await.unwrap();
            assert_eq!(counts.total_unread, alerting, "{scope}");
            assert_eq!(counts.muted_unread, ordinary.len() as i64, "{scope}");
            let all = ListNotificationsQuery {
                recipient: user,
                unread_only: true,
                before_id: None,
                limit: 50,
            };
            let stored = store.list(all).await.unwrap().items;
            assert_eq!(stored.len(), security.len() + ordinary.len(), "{scope}");
            let groups = ListNotificationObjectGroupsQuery {
                recipient: user,
                unread_only: false,
                before: None,
                limit: 50,
            };
            for group in store.list_object_groups(groups).await.unwrap().items {
                let only_ordinary = group.link == screen("platform-requests");
                let muted = only_ordinary && scope != "category";
                assert_eq!(group.muted, muted, "{scope}: {:?}", group.link);
            }
            assert_eq!(
                store.list_policies(policies).await.unwrap(),
                before,
                "{scope}"
            );
        })
        .await;
    }
}
