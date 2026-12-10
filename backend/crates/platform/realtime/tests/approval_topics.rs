// SPDX-License-Identifier: LicenseRef-Proprietary
//! A return and every head appointment change refresh open screens: each audit action
//! these writers emit has a realtime topic.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use sqlx::PgPool;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn returns_and_head_appointments_have_realtime_topics(pool: PgPool) {
    for (target_type, action, resource_type) in [
        (
            "org_change_approval_step",
            "org_change.step.return",
            "org_change",
        ),
        ("org_unit", "org_unit.head_appoint", "org_unit"),
        ("org_unit", "org_unit.head_end", "org_unit"),
        ("workplace", "workplace.head_appoint", "workplace"),
        ("workplace", "workplace.head_end", "workplace"),
    ] {
        let mapped: Option<String> = sqlx::query_scalar(
            "SELECT resource_type FROM realtime_topic_map WHERE target_type = $1 AND action = $2",
        )
        .bind(target_type)
        .bind(action)
        .fetch_optional(&pool)
        .await
        .unwrap();
        assert_eq!(mapped.as_deref(), Some(resource_type), "{action}");
    }
}
