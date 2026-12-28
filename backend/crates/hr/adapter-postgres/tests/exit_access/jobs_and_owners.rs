// SPDX-License-Identifier: LicenseRef-Proprietary
//! One question for both ways a login ends with the job: a second job here keeps it, an owner hands over first.
use super::after_the_last_day::{ACTIVE, SESSIONS};
use super::*;

const HOLDS: &str = "SELECT is_tenant_ops FROM users WHERE id = $1";
const ROLES: &str = "SELECT count(*) FROM access_grants WHERE account_id = $1 AND status = 'ACTIVE' \
     AND (valid_to IS NULL OR valid_to > '2027-01-01')";
const STEP: &str = "SELECT i.status FROM lifecycle_case_items i JOIN lifecycle_cases c ON c.org_id = i.org_id \
     AND c.id = i.case_id WHERE c.employee_id = $1 AND i.item_key = 'X16'";
const HANDOVERS: &str = "SELECT count(*) FROM audit_events WHERE action = 'user.access.end_on_exit' \
     AND target_id = $1::text AND (after_snap ->> 'ops_handover_required')::boolean";

impl World {
    pub(crate) async fn punch(
        &self,
        employee: Uuid,
        account: Uuid,
        day: Date,
        kind: &str,
        after: &str,
    ) {
        sqlx::query(
            "INSERT INTO employee_attendance_records (org_id, employee_id, actor_user_id, kind, work_date, \
                 state_after, idempotency_key) VALUES ($1, $2, $3, $4, $5, $6, gen_random_uuid()::text)",
        )
        .bind(self.org)
        .bind(employee)
        .bind(account)
        .bind(kind)
        .bind(day)
        .bind(after)
        .execute(&self.owner)
        .await
        .unwrap();
    }

    /// The same person starts a second job here; the login stays linked to the first.
    async fn second_job(&self, first: Uuid) -> Uuid {
        let job: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (org_id, company, name, position, job, source_filename, source_sheet, \
                 source_row, source_key, hire_date) \
             SELECT org_id, 'Other Co', name, position, job, 'console', 'console', 1, 'second job', '2026-02-01' \
               FROM employees WHERE id = $1 RETURNING id",
        )
        .bind(first)
        .fetch_one(&self.owner)
        .await
        .unwrap();
        let bound = sqlx::query(
            "INSERT INTO employee_person_bindings (org_id, employee_id, person_id, payload_digest, origin) \
             SELECT org_id, $2, person_id, payload_digest, 'binding' FROM employee_person_bindings \
              WHERE employee_id = $1",
        )
        .bind(first)
        .bind(job)
        .execute(&self.owner)
        .await
        .unwrap();
        assert_eq!(bound.rows_affected(), 1);
        job
    }

    /// An owner login whose holder left the company in January.
    async fn owner_who_left(&self) -> Uuid {
        let (_, account) = self.left_in_january().await;
        sqlx::query(
            "UPDATE users SET is_tenant_ops = true, roles = ARRAY['SUPER_ADMIN'] WHERE id = $1",
        )
        .bind(account)
        .execute(&self.owner)
        .await
        .unwrap();
        account
    }

    async fn ops_holds(&self, holds: bool) {
        sqlx::query("UPDATE users SET is_tenant_ops = $2 WHERE id = $1")
            .bind(self.ops.user_id.as_uuid())
            .bind(holds)
            .execute(&self.owner)
            .await
            .unwrap();
    }
}

/// regression: HR's confirmation closed the login of somebody who goes on in a second job here.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_second_job_keeps_the_login_until_it_ends_too(pool: PgPool) {
    let w = world(pool).await;
    let (first, account) = w.hr_worker().await;
    let second = w.second_job(first).await;
    let today = kst_today();

    w.exit(first, today.previous_day().unwrap()).await.unwrap();
    w.hr.apply_due(today).await.unwrap();
    assert!(
        w.scalar::<bool>(ACTIVE, account).await,
        "the second job goes on"
    );
    assert_eq!(w.scalar::<i64>(SESSIONS, account).await, 1);
    assert_eq!(w.scalar::<i64>(ROLES, account).await, 2);
    assert_eq!(w.scalar::<String>(STEP, first).await, "NOT_APPLICABLE");

    // Its own last day is confirmed ahead: until then it is worked.
    w.exit(second, today.next_day().unwrap()).await.unwrap();
    w.hr.apply_due(today).await.unwrap();
    assert!(w.scalar::<bool>(ACTIVE, account).await, "worked until then");
    let after = today.next_day().and_then(Date::next_day).unwrap();
    w.hr.apply_due(after).await.unwrap();
    assert!(!w.scalar::<bool>(ACTIVE, account).await, "no job is left");
}

/// The step "access ended" is done by the end, not by the plan.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_step_is_done_when_the_login_is_closed(pool: PgPool) {
    let w = world(pool).await;
    let (employee, _) = w.hr_worker().await;
    let last_day = kst_today().next_day().unwrap();
    w.exit(employee, last_day).await.unwrap();
    assert_ne!(w.scalar::<String>(STEP, employee).await, "DONE_OBSERVED");
    w.hr.apply_due(last_day.next_day().unwrap()).await.unwrap();
    assert_eq!(w.scalar::<String>(STEP, employee).await, "DONE_OBSERVED");
}

/// regression: an owner who left kept everything, and nobody was told.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_owner_who_left_loses_the_login_when_another_owner_stays(pool: PgPool) {
    let w = world(pool).await;
    let account = w.owner_who_left().await;
    w.hr.apply_due(kst_today()).await.unwrap();
    assert!(!w.scalar::<bool>(ACTIVE, account).await);
    assert!(!w.scalar::<bool>(HOLDS, account).await, "no owner any more");
    assert_eq!(w.scalar::<i64>(SESSIONS, account).await, 0);
    let ended: i64 = w
        .scalar(
            "SELECT count(*) FROM audit_events WHERE action = 'user.access.end_on_exit' \
             AND target_id = $1::text AND (after_snap ->> 'ops_holding_ended')::boolean",
            account,
        )
        .await;
    assert_eq!(ended, 1, "the receipt says so");
    let ops = *w.ops.user_id.as_uuid();
    assert!(w.scalar::<bool>(HOLDS, ops).await);
}

/// The last owner is signed out, once, and the login waits for the handover; then it closes like any other. Of two who
/// left together one waits.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_last_owner_hands_over_first(pool: PgPool) {
    let w = world(pool).await;
    let one = w.owner_who_left().await;
    w.ops_holds(false).await;
    let two = w.owner_who_left().await;
    let today = kst_today();
    for _ in 1..=2 {
        w.hr.apply_due(today).await.unwrap();
    }
    let (last, first) = (one.max(two), one.min(two));
    assert!(!w.scalar::<bool>(ACTIVE, first).await);
    assert!(w.scalar::<bool>(ACTIVE, last).await && w.scalar::<bool>(HOLDS, last).await);
    assert_eq!(w.scalar::<i64>(SESSIONS, last).await, 0, "signed out");
    assert_eq!(w.scalar::<i64>(HANDOVERS, last).await, 1, "written once");

    w.ops_holds(true).await;
    w.hr.apply_due(today).await.unwrap();
    assert!(!w.scalar::<bool>(ACTIVE, last).await, "handed over");
}
