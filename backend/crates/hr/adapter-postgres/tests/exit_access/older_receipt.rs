// SPDX-License-Identifier: LicenseRef-Proprietary
//! What the releases before wrote about an exit keeps its old meaning.
use super::after_the_last_day::{ACTIVE, SESSIONS};
use super::jobs_and_owners::HOLDS;
use super::*;
use console_platform_authz::access::only_hands_over_tx;

impl World {
    /// The receipt of a planned exit as they wrote it: a handover for every owner, and the end as a list of numbers.
    async fn receipt_of_the_release_before(&self, employee: Uuid, account: Uuid, ends: Date) {
        let ends_at = ends
            .midnight()
            .assume_offset(UtcOffset::from_hms(9, 0, 0).unwrap());
        sqlx::query(
            "INSERT INTO audit_events (id, org_id, actor, action, target_type, target_id, trace_id, span_id, \
                 occurred_at, before_snap, after_snap) \
             VALUES (gen_random_uuid(), $1, $2, 'user.access.end_on_exit', 'user', $3, repeat('a', 32), \
                 repeat('b', 16), now() + interval '1 second', $4, $5)",
        )
        .bind(self.org)
        .bind(self.ops.user_id.as_uuid())
        .bind(account.to_string())
        .bind(json!({ "is_active": true }))
        .bind(json!({
            "employee_id": employee, "ends_at": ends_at, "grants_ended": 2, "suspended": false,
            "ops_handover_required": true,
        }))
        .execute(&self.owner)
        .await
        .unwrap();
    }
}

/// regression: an exit confirmed ahead on the release before shut an owner out as soon as this one ran.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_owner_with_an_older_planned_exit_works_until_the_last_day(pool: PgPool) {
    let w = world(pool).await;
    let today = kst_today();
    let last_day = today.next_day().unwrap();
    let after = last_day.next_day().unwrap();
    for another_owner in [true, false] {
        let (employee, account) = w.hr_worker().await;
        w.exit(employee, last_day).await.unwrap();
        w.ops_holds(another_owner).await;
        sqlx::query("UPDATE users SET is_tenant_ops = true WHERE id = $1")
            .bind(account)
            .execute(&w.owner)
            .await
            .unwrap();
        w.receipt_of_the_release_before(employee, account, after)
            .await;

        w.hr.apply_due(today).await.unwrap();
        let mut tx = w.owner.begin().await.unwrap();
        assert!(
            !only_hands_over_tx(&mut tx, w.org, account, today)
                .await
                .unwrap(),
            "everything stays open, another owner: {another_owner}"
        );
        tx.rollback().await.unwrap();
        assert!(w.scalar::<bool>(ACTIVE, account).await);
        assert!(w.scalar::<bool>(HOLDS, account).await);
        assert_eq!(w.scalar::<i64>(SESSIONS, account).await, 1);

        // Then it ends as for everybody: closed, or waiting for the handover.
        w.hr.apply_due(after).await.unwrap();
        assert_eq!(w.scalar::<bool>(ACTIVE, account).await, !another_owner);
        assert_eq!(w.scalar::<i64>(SESSIONS, account).await, 0);
    }
}
