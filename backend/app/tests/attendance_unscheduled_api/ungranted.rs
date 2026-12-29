// SPDX-License-Identifier: LicenseRef-Proprietary
//! Somebody without the right to read attendance learns nothing from the refused board.
use super::support::{ctx, tenant};
use http::StatusCode;
use sqlx::PgPool;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn day_board_refuses_ungranted_read_without_aggregate_disclosure(pool: PgPool) {
    let (org, user) = tenant(&pool, &["MEMBER"]).await;
    let member = ctx(&pool, org, user, &["MEMBER"], None).await;
    let (status, body) = member
        .call(
            "GET",
            "/api/v1/attendance/days?date=2026-10-06&mark=NO_RECORD",
            None,
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "forbidden");
    assert!(body.get("issue_groups").is_none());
    assert!(body.get("ledger").is_none());
}
