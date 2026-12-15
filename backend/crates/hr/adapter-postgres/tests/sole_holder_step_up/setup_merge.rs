// SPDX-License-Identifier: LicenseRef-Proprietary
//! Setup has no approvals: a merge applies after its step-up even when another holder could
//! approve and the route is configured, because the merge itself reads the phase.
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn in_setup_a_merge_applies_after_its_step_up_with_a_route_configured(pool: PgPool) {
    let w = setup_world(&pool).await;
    let mut key = enroll(&pool, &w, w.hr_one).await;
    let envelope = step_up(&pool, &mut key, merge_binding(w.in_a, w.in_b)).await;
    let body: ResolveIdentityRequest = serde_json::from_value(json!({
        "verdict": "SAME", "keep_employee_id": w.in_b, "reason_code": "DUPLICATE"
    }))
    .unwrap();
    let body = ResolveIdentityRequest {
        step_up: Some(envelope),
        ..body
    };
    let done =
        w.hr.resolve_identity(w.hr(w.hr_one), &passkey_service(), w.in_a, body, SECOND)
            .await
            .unwrap();
    assert_eq!(done.merged_into_employee_id, Some(w.in_b));
}
