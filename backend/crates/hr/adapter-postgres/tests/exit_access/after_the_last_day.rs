// SPDX-License-Identifier: LicenseRef-Proprietary
//! The login closes by itself once the last working day is over; nobody has to come back for it.
use super::*;

const ACTIVE: &str = "SELECT is_active FROM users WHERE id = $1";
const SESSIONS: &str =
    "SELECT count(*) FROM auth_refresh_token_families WHERE user_id = $1 AND revoked_at IS NULL";
/// What the daily run wrote, never in the name of a person.
const CLOSED: &str = "SELECT count(*) FROM audit_events WHERE action = 'user.access.end_on_exit' \
     AND target_id = $1::text AND actor IS NULL AND source = 'SCHEDULER' \
     AND (after_snap ->> 'suspended')::boolean";

impl World {
    /// Somebody whose exit was recorded long ago and whose login nobody closed.
    async fn left_in_january(&self) -> (Uuid, Uuid) {
        let (employee, account) = self.hr_worker().await;
        sqlx::query(
            "UPDATE employees SET employment_status = 'EXITED', exit_date = '2026-01-31' WHERE id = $1",
        )
        .bind(employee)
        .execute(&self.owner)
        .await
        .unwrap();
        (employee, account)
    }

    async fn passkey(&self, account: Uuid) {
        sqlx::query(
            "INSERT INTO auth_webauthn_credentials (user_id, org_id, credential_id, passkey_json) \
             SELECT id, org_id, 'key-' || id, '{}' FROM users WHERE id = $1",
        )
        .bind(account)
        .execute(&self.owner)
        .await
        .unwrap();
    }
}

/// regression: an exit confirmed ahead, or on the last day itself, left the login open for good.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_login_closes_once_the_last_day_is_over(pool: PgPool) {
    let w = world(pool).await;
    let today = kst_today();
    for last_day in [today.next_day().unwrap(), today] {
        let (employee, account) = w.hr_worker().await;
        w.exit(employee, last_day).await.unwrap();

        w.hr.apply_due(last_day).await.unwrap();
        assert!(
            w.scalar::<bool>(ACTIVE, account).await,
            "the last day is still worked"
        );

        for run in 1..=2 {
            w.hr.apply_due(last_day.next_day().unwrap()).await.unwrap();
            assert!(!w.scalar::<bool>(ACTIVE, account).await, "run {run}");
            assert_eq!(w.scalar::<i64>(SESSIONS, account).await, 0, "run {run}");
            assert_eq!(w.scalar::<i64>(CLOSED, account).await, 1, "run {run}");
        }
    }
}

/// People who left before the run looked after them: closed once, however many runs meet, and written down.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn logins_left_open_by_earlier_exits_close_once(pool: PgPool) {
    let w = world(pool).await;
    let (_, account) = w.left_in_january().await;
    let (_, working) = w.hr_worker().await;
    let today = kst_today();

    let (one, other) = tokio::join!(w.hr.apply_due(today), w.hr.apply_due(today));
    one.unwrap();
    other.unwrap();
    assert!(!w.scalar::<bool>(ACTIVE, account).await);
    assert_eq!(w.scalar::<i64>(SESSIONS, account).await, 0);
    assert_eq!(w.scalar::<i64>(CLOSED, account).await, 1);
    assert!(w.scalar::<bool>(ACTIVE, working).await);

    // Opened again on purpose: that decision stands.
    sqlx::query("UPDATE users SET is_active = true WHERE id = $1")
        .bind(account)
        .execute(&w.owner)
        .await
        .unwrap();
    w.hr.apply_due(today).await.unwrap();
    assert!(w.scalar::<bool>(ACTIVE, account).await);
}

/// Negative: the owner login waits for its handover, and a second job here keeps the login of the person.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_owner_login_and_a_person_with_another_job_stay(pool: PgPool) {
    let w = world(pool).await;
    let (first_job, account) = w.left_in_january().await;
    sqlx::query(
        "INSERT INTO employees (org_id, company, name, source_filename, source_sheet, source_row, \
             source_key, hire_date, employee_number, birth_date) \
         SELECT org_id, 'Other Co', name, 'console', 'console', 1, 'second job', '2026-02-01', 'E-1', '1990-03-07' \
           FROM employees WHERE id = $1",
    )
    .bind(first_job)
    .execute(&w.owner)
    .await
    .unwrap();
    // One person, two records of employment.
    let bound = sqlx::query(
        "INSERT INTO employee_person_bindings (org_id, employee_id, person_id, payload_digest, origin) \
         SELECT b.org_id, e.id, b.person_id, b.payload_digest, 'binding' FROM employee_person_bindings b \
           JOIN employees e ON e.org_id = b.org_id AND e.source_key = 'second job' \
          WHERE b.org_id = $1 AND b.employee_id = $2",
    )
    .bind(w.org)
    .bind(first_job)
    .execute(&w.owner)
    .await
    .unwrap();
    assert_eq!(bound.rows_affected(), 1);

    let owner = *w.ops.user_id.as_uuid();
    let (gone, theirs) = w.left_in_january().await;
    for (user, employee) in [(theirs, None), (owner, Some(gone))] {
        sqlx::query("UPDATE users SET employee_id = $2 WHERE id = $1")
            .bind(user)
            .bind(employee)
            .execute(&w.owner)
            .await
            .unwrap();
    }

    w.hr.apply_due(kst_today()).await.unwrap();
    assert!(w.scalar::<bool>(ACTIVE, account).await, "another job here");
    assert!(w.scalar::<bool>(ACTIVE, owner).await, "the owner login");
    assert_eq!(w.scalar::<i64>(CLOSED, owner).await, 0);
}

const PASSKEYS: &str = "SELECT count(*) FROM auth_webauthn_credentials WHERE user_id = $1";
const PAPERS: &str = "SELECT former_until FROM users WHERE id = $1";

/// The login is off, the sessions are over, and the passkeys stay for the own pay slips and certificates: for the days
/// the company sets, counted from the end of the last working day. Then the passkeys go too.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_passkeys_stay_for_the_own_papers_and_go_with_them(pool: PgPool) {
    let w = world(pool).await;
    let today = kst_today();
    let yesterday = today.previous_day().unwrap();
    // One exit is confirmed after the last day, one before it and closed by the daily run.
    let mut accounts = Vec::new();
    for last_day in [yesterday, today] {
        let (employee, account) = w.hr_worker().await;
        w.passkey(account).await;
        w.exit(employee, last_day).await.unwrap();
        w.hr.apply_due(last_day.next_day().unwrap()).await.unwrap();

        assert!(!w.scalar::<bool>(ACTIVE, account).await);
        assert_eq!(w.scalar::<i64>(SESSIONS, account).await, 0);
        assert_eq!(w.scalar::<i64>(PASSKEYS, account).await, 1);
        let end = (last_day + time::Duration::days(91))
            .midnight()
            .assume_offset(UtcOffset::from_hms(9, 0, 0).unwrap());
        assert_eq!(
            w.scalar::<Option<OffsetDateTime>>(PAPERS, account).await,
            Some(end)
        );
        accounts.push(account);
    }

    sqlx::query("UPDATE users SET former_until = now() - interval '1 second' WHERE id = $1")
        .bind(accounts[0])
        .execute(&w.owner)
        .await
        .unwrap();
    for _ in 1..=2 {
        w.hr.apply_due(today).await.unwrap();
        assert_eq!(w.scalar::<i64>(PASSKEYS, accounts[0]).await, 0);
        assert_eq!(
            w.scalar::<Option<OffsetDateTime>>(PAPERS, accounts[0])
                .await,
            None
        );
        let told = "SELECT count(*) FROM audit_events WHERE action = 'auth.passkey.revoke_all' \
                     AND target_id = $1::text AND source = 'SCHEDULER'";
        assert_eq!(w.scalar::<i64>(told, accounts[0]).await, 1);
    }
    assert_eq!(
        w.scalar::<i64>(PASSKEYS, accounts[1]).await,
        1,
        "still running"
    );
}

/// Negative: a login somebody blocked before the exit stays blocked, and one that left long ago gets no time any more.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_blocked_login_and_an_old_exit_get_no_time(pool: PgPool) {
    let w = world(pool).await;
    let (employee, blocked) = w.hr_worker().await;
    sqlx::query("UPDATE users SET is_active = false WHERE id = $1")
        .bind(blocked)
        .execute(&w.owner)
        .await
        .unwrap();
    w.exit(employee, kst_today().previous_day().unwrap())
        .await
        .unwrap();
    let (_, long_gone) = w.left_in_january().await;
    w.passkey(long_gone).await;
    w.hr.apply_due(kst_today()).await.unwrap();

    for account in [blocked, long_gone] {
        assert!(!w.scalar::<bool>(ACTIVE, account).await);
        assert_eq!(w.scalar::<i64>(PASSKEYS, account).await, 0);
        assert_eq!(
            w.scalar::<Option<OffsetDateTime>>(PAPERS, account).await,
            None
        );
    }
}
