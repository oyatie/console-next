// SPDX-License-Identifier: LicenseRef-Proprietary
//! After go-live: the setup draft of a legal entity is no longer accepted.

use super::{audits, corporation, ctx};
use http::StatusCode;
use sqlx::PgPool;

/// After go-live the whole record is required: a legal entity without its number is refused, with
/// nothing written.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_a_legal_entity_without_its_number_is_refused(pool: PgPool) {
    let c = ctx(&pool).await;
    sqlx::query("UPDATE tenant_phase SET phase = 'OPERATING'")
        .execute(&pool)
        .await
        .unwrap();
    let (status, body) = c
        .call(
            "POST",
            "/api/v1/legal-entities",
            Some(corporation("Dara Holdings", None, false)),
        )
        .await;
    assert_eq!(
        (status, body["error"]["errors"][0]["code"].as_str()),
        (StatusCode::UNPROCESSABLE_ENTITY, Some("required"))
    );
    assert_eq!(
        audits(&pool, "legal_entity.create").await,
        0,
        "nothing written"
    );
}
