// SPDX-License-Identifier: LicenseRef-Proprietary
//! The login closes by itself once the last working day is over; nobody has to come back for it.
use super::*;

pub(crate) const ACTIVE: &str = "SELECT is_active FROM users WHERE id = $1";
pub(crate) const SESSIONS: &str =
    "SELECT count(*) FROM auth_refresh_token_families WHERE user_id = $1 AND revoked_at IS NULL";
/// What the daily run wrote, never in the name of a person.
const CLOSED: &str = "SELECT count(*) FROM audit_events WHERE action = 'user.access.end_on_exit' \
     AND target_id = $1::text AND actor IS NULL AND source = 'SCHEDULER' \
     AND (after_snap ->> 'suspended')::boolean";

impl World {
    /// Somebody whose exit was recorded long ago and whose login nobody closed.
    pub(crate) async fn left_in_january(&self) -> (Uuid, Uuid) {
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

/// The night shift of the last day is finished with the same login; a clock nobody stopped holds it until noon at most.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_open_last_shift_holds_the_login_for_twelve_hours(pool: PgPool) {
    let w = world(pool).await;
    let today = kst_today();
    let days_ago = today.previous_day().unwrap().previous_day().unwrap();
    for (last_day, still_open) in [(today, true), (days_ago, false)] {
        let (employee, account) = w.hr_worker().await;
        sqlx::query(
            "UPDATE employees SET employment_status = 'EXITED', exit_date = $2, exit_on = $2::date WHERE id = $1",
        )
        .bind(employee)
        .bind(last_day.to_string())
        .execute(&w.owner)
        .await
        .unwrap();
        w.punch(employee, account, last_day, "CLOCK_IN", "CLOCKED_IN")
            .await;
        let after = last_day.next_day().unwrap();
        w.hr.apply_due(after).await.unwrap();
        assert_eq!(
            w.scalar::<bool>(ACTIVE, account).await,
            still_open,
            "{last_day}"
        );
        if still_open {
            w.punch(employee, account, last_day, "CLOCK_OUT", "OFF_DUTY")
                .await;
            w.hr.apply_due(after).await.unwrap();
            assert!(!w.scalar::<bool>(ACTIVE, account).await, "clocked out");
        }
    }
}

/// What the run writes names nobody: a role that has not begun was taken by no person, and an open code ends too.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_role_not_begun_and_an_open_code_end_without_a_name(pool: PgPool) {
    let w = world(pool).await;
    let (_, account) = w.left_in_january().await;
    sqlx::query(
        "UPDATE access_grants SET valid_from = now() + interval '3 days' WHERE account_id = $1",
    )
    .bind(account)
    .execute(&w.owner)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO auth_bootstrap_credentials (id, user_id, token_hash, issued_at, expires_at, org_id, single_use) \
         VALUES (gen_random_uuid(), $1, decode(repeat('ab', 32), 'hex'), now(), now() + interval '7 days', $2, true)",
    )
    .bind(account)
    .bind(w.org)
    .execute(&w.owner)
    .await
    .unwrap();

    w.hr.apply_due(kst_today()).await.unwrap();
    let ever_counts: i64 = w
        .scalar(
            "SELECT count(*) FROM access_grants WHERE account_id = $1 AND status <> 'REVOKED' \
             AND (valid_to IS NULL OR valid_to > valid_from + interval '1 second')",
            account,
        )
        .await;
    let named: i64 = w
        .scalar(
            "SELECT count(*) FROM access_grants WHERE account_id = $1 AND revoked_by IS NOT NULL",
            account,
        )
        .await;
    let codes: i64 = w
        .scalar(
            "SELECT count(*) FROM auth_bootstrap_credentials WHERE user_id = $1 AND revoked_at IS NULL",
            account,
        )
        .await;
    assert_eq!((ever_counts, named, codes), (0, 0, 0));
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
