// SPDX-License-Identifier: LicenseRef-Proprietary
//! Setup has no approvals: a merge applies at once, with no passkey, even when another holder
//! could approve and the route is configured, because the merge itself reads the phase.
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn in_setup_a_merge_applies_at_once_with_a_route_configured(pool: PgPool) {
    let w = setup_world(&pool).await;
    let body: ResolveIdentityRequest = serde_json::from_value(json!({
        "verdict": "SAME", "keep_employee_id": w.in_b, "reason_code": "DUPLICATE"
    }))
    .unwrap();
    let done =
        w.hr.resolve_identity(w.hr(w.hr_one), &passkey_service(), w.in_a, body, SECOND)
            .await
            .unwrap();
    assert_eq!(done.merged_into_employee_id, Some(w.in_b));
}
