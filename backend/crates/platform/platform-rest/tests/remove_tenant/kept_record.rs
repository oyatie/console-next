// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who did what in an erased company stays provable for as long as the company had to keep it.
use super::due_erase::run_due;
use super::every_table_erase::admin_of;
use super::*;
use serde_json::json;

const RECORD: &str = "INSERT INTO audit_events (org_id, actor, actor_display, ip, user_agent, action, target_type, target_id,
        after_snap, trace_id, span_id, occurred_at)
    VALUES ($1, $2, 'Kept name', '192.0.2.7', 'Kept browser', 'test.kept', 'employee', $3, $4,
        repeat('a', 32), repeat('b', 16), '2026-02-28T00:00:00Z')";

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_record_of_an_erased_company_is_kept_for_its_own_retention(owner: PgPool) {
    let h = Harness::new(&owner).await;
    let operator = seed_platform_admin(&owner).await;
    let token = h.token(operator, OrgId::platform(), true).await;
    let service = h.service();
    let leaving = onboard(&service, &token, "leaving").await;
    let staying = onboard(&service, &token, "staying").await;
    archive_org(&service, &token, leaving).await;
    let person = admin_of(&owner, leaving).await;

    let mut tx = owner.begin().await.unwrap();
    // The values themselves are under test, not who may set them.
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await
        .unwrap();
    for (key, years) in [
        ("audit.access_log.retention", 5),
        ("audit.permission_change.retention", 1),
    ] {
        sqlx::query(
            "INSERT INTO tenant_setting_overrides (org_id, key, value, set_by, reason_code)
             VALUES ($1, $2, to_jsonb($3::int), $4, 'test')",
        )
        .bind(leaving)
        .bind(key)
        .bind(years)
        .bind(person)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    for (org, target, after) in [
        (leaving, "looked", json!({"self_read": false})),
        (leaving, "changed", json!({"name": "Kept unit"})),
        (staying, "other", json!({"self_read": false})),
    ] {
        sqlx::query(RECORD)
            .bind(org)
            .bind(admin_of(&owner, org).await)
            .bind(target)
            .bind(after)
            .execute(&owner)
            .await
            .unwrap();
    }

    erase::due(&owner, leaving, *operator.as_uuid()).await;
    assert_eq!(run_due(&h).await, 1);

    // The longer value the company chose holds; a shorter one never goes below the legal floor.
    for (target, until) in [("looked", "2031-02-28"), ("changed", "2029-02-28")] {
        let kept: (Option<Uuid>, Option<Uuid>, String, String, String, String) = sqlx::query_as(
            "SELECT org_id, actor, actor_display, ip, user_agent, (keep_until AT TIME ZONE 'UTC')::date::text
               FROM audit_events WHERE action = 'test.kept' AND target_id = $1 AND erased_org_id = $2",
        )
        .bind(target)
        .bind(leaving)
        .fetch_one(&owner)
        .await
        .unwrap();
        let expected = (
            None,
            Some(person),
            "Kept name".to_owned(),
            "192.0.2.7".to_owned(),
            "Kept browser".to_owned(),
            until.to_owned(),
        );
        assert_eq!(kept, expected, "{target}");
    }
    let (unmarked, proven): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM audit_events WHERE org_id = $2 AND (erased_org_id IS NOT NULL OR keep_until IS NOT NULL)),
                (SELECT count(*) FROM erasure_ledger l JOIN tenant_erase_requests r
                   ON (r.target_org_id, r.erasure_witness_seq) = (l.org_id, l.seq) WHERE l.org_id = $1)",
    )
    .bind(leaving)
    .bind(staying)
    .fetch_one(&owner)
    .await
    .unwrap();
    assert_eq!(
        (unmarked, proven),
        (0, 1),
        "the reference leads to the proof"
    );

    // No customer's session reads them, not even one that still names the erased company.
    for org in [leaving, staying] {
        let mut tx = h.rt_pool.begin().await.unwrap();
        sqlx::query("SELECT set_config('app.current_org', $1, true)")
            .bind(org.to_string())
            .execute(&mut *tx)
            .await
            .unwrap();
        let seen: i64 =
            sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE erased_org_id IS NOT NULL")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(seen, 0);
    }
}
