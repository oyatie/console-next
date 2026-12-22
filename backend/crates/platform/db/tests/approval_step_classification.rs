// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]
use sqlx::PgPool;
static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// A step's resolved approver set holds the same kind of value as its assigned
/// approver, so it carries the same class.
#[sqlx::test(migrator = "MIGRATOR")]
async fn an_approver_set_is_classified_as_its_assigned_approver_is(pool: PgPool) {
    for table in ["payroll_run_approval_steps", "org_change_approval_steps"] {
        let comments: Vec<(String, Option<String>)> = sqlx::query_as(
            "SELECT a.attname::text, col_description(a.attrelid, a.attnum) FROM pg_attribute a \
             WHERE a.attrelid = to_regclass($1) \
               AND a.attname IN ('assigned_user_id', 'eligible_user_ids') ORDER BY a.attname",
        )
        .bind(table)
        .fetch_all(&pool)
        .await
        .unwrap();
        let class = |column: &str| {
            comments
                .iter()
                .find(|(name, _)| name == column)
                .and_then(|(_, comment)| comment.as_deref())
                .and_then(|comment| comment.split_whitespace().next())
                .map(str::to_owned)
        };
        assert_eq!(
            class("assigned_user_id").as_deref(),
            Some("pd:personal"),
            "{table}"
        );
        assert_eq!(
            class("eligible_user_ids").as_deref(),
            Some("pd:personal"),
            "{table}"
        );
    }
}
