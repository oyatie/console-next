// SPDX-License-Identifier: LicenseRef-Proprietary
//! What ends an approval, what makes a due erasure wait, and how long one may take.
use super::due_erase::{an_hour_later, failure, run_due};
use super::*;
use time::Date;

/// An archived company whose erasure two operators asked for and whose waiting time is over.
async fn due_company(owner: &PgPool, h: &Harness, admin: UserId, slug: &str) -> Uuid {
    let token = h.token(admin, OrgId::platform(), true).await;
    let org = onboard(&h.service(), &token, slug).await;
    archive_org(&h.service(), &token, org).await;
    erase::due(owner, org, *admin.as_uuid()).await;
    org
}

async fn overdue(h: &Harness) -> Vec<Uuid> {
    let erases = PlatformProvisioner::overdue_tenant_erases(&h.rt_pool).await;
    erases.unwrap().iter().map(|e| e.target_org_id).collect()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_customer_who_came_back_is_not_erased_on_the_old_approval(owner: PgPool) {
    let h = Harness::new(&owner).await;
    let admin = seed_platform_admin(&owner).await;
    let token = h.token(admin, OrgId::platform(), true).await;
    for back_as in ["ACTIVE", "SUSPENDED"] {
        let org = due_company(&owner, &h, admin, &back_as.to_lowercase()).await;
        set_org_status(&h.service(), &token, org, back_as).await;
        archive_org(&h.service(), &token, org).await;

        assert_eq!(run_due(&h).await, 0, "{back_as}");
        assert!(org_exists(&owner, org).await);
        let ended: (bool, Option<Uuid>, String, Value) = sqlx::query_as(
            "SELECT r.cancelled_at IS NOT NULL, r.cancelled_by, a.after_snap->>'reason_code', a.before_snap
               FROM tenant_erase_requests r JOIN audit_events a
                 ON a.target_id = r.id::text AND a.action = 'platform.tenant.erase.cancel' AND a.org_id = r.org_id
              WHERE r.target_org_id = $1",
        )
        .bind(org)
        .fetch_one(&owner)
        .await
        .unwrap();
        assert_eq!(
            (ended.0, ended.1, ended.2.as_str()),
            (true, None, "tenant_returned")
        );
        assert_eq!(ended.3["approved_by"], admin.to_string());
        assert_eq!(overdue(&h).await, Vec::<Uuid>::new());

        erase::due(&owner, org, *admin.as_uuid()).await;
        assert_eq!(run_due(&h).await, 1, "two operators asked again");
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_hold_or_a_kept_record_makes_an_approved_erasure_wait_and_is_named(owner: PgPool) {
    let h = Harness::new(&owner).await;
    let admin = seed_platform_admin(&owner).await;
    let org = due_company(&owner, &h, admin, "held").await;
    assert_eq!(overdue(&h).await, [org]);
    let told = async || {
        let read = PlatformProvisioner::new(Duration::ZERO)
            .read_tenant_erase(&h.rt_pool, org, OffsetDateTime::now_utc())
            .await
            .unwrap();
        (read.legal_hold, read.hold_reason, read.hold_until)
    };
    let hold: Uuid = sqlx::query_scalar("SELECT audit_legal_hold_place($1,'CASE','order','Court order 7',$2,repeat('a',32)::char(32),repeat('b',16)::char(16),now())")
        .bind(org).bind(admin.as_uuid()).fetch_one(&owner).await.unwrap();
    assert_eq!(told().await, (true, Some("Court order 7".to_owned()), None));
    assert_eq!(run_due(&h).await, 0);
    assert_eq!(overdue(&h).await, Vec::<Uuid>::new());
    sqlx::query("SELECT audit_legal_hold_release($1,'closed',$2,repeat('c',32)::char(32),repeat('d',16)::char(16),now())")
        .bind(hold).bind(admin.as_uuid()).execute(&owner).await.unwrap();
    assert_eq!(
        overdue(&h).await,
        Vec::<Uuid>::new(),
        "the hour counts from the end of the hold"
    );

    // The date is under test, not the support request it belongs to.
    let support_record = async |sql: &'static str, until: Date| {
        let mut tx = owner.begin().await.unwrap();
        sqlx::query("SET LOCAL session_replication_role = replica")
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query(sql)
            .bind(org)
            .bind(until)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    };
    let today = OffsetDateTime::now_utc().date();
    let until = today + Duration::days(30);
    support_record(
        "INSERT INTO object_lifecycles (org_id, object_type, object_id, current_state, retention_until)
         VALUES ($1, 'support_ticket', gen_random_uuid(), 'closed', $2)",
        until,
    )
    .await;
    assert_eq!(
        told().await,
        (true, None, Some(until - Duration::days(1))),
        "the last day it is kept"
    );
    assert_eq!(run_due(&h).await, 0);
    assert_eq!(failure(&h, org).await, None, "a kept record is no failure");
    assert_eq!(overdue(&h).await, Vec::<Uuid>::new());

    support_record(
        "UPDATE object_lifecycles SET retention_until = $2, updated_at = now() WHERE org_id = $1",
        today - Duration::days(1),
    )
    .await;
    assert_eq!(overdue(&h).await, Vec::<Uuid>::new(), "released just now");
    assert_eq!(run_due(&h).await, 1, "it runs as soon as nothing is kept");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn no_erasure_starts_while_production_may_change_its_release(owner: PgPool) {
    for (due, start) in [
        ("2026-12-28 23:29:59+09", "2026-12-28 23:29:59+09"),
        ("2026-12-28 23:30:00+09", "2026-12-29 06:00:00+09"),
        ("2026-12-29 00:20:00+09", "2026-12-29 06:00:00+09"),
        ("2026-12-28 20:59:59+00", "2026-12-29 06:00:00+09"),
        ("2026-12-29 06:00:00+09", "2026-12-29 06:00:00+09"),
    ] {
        let moved: bool = sqlx::query_scalar(
            "SELECT platform_erasure_start($1::text::timestamptz) = $2::text::timestamptz",
        )
        .bind(due)
        .bind(start)
        .fetch_one(&owner)
        .await
        .unwrap();
        assert!(moved, "{due}");
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_attempt_whose_session_died_waits_an_hour_too(owner: PgPool) {
    let h = Harness::new(&owner).await;
    let admin = seed_platform_admin(&owner).await;
    let org = due_company(&owner, &h, admin, "died").await;
    let claimed: Option<Uuid> = sqlx::query_scalar("SELECT platform_claim_due_tenant_erase()")
        .fetch_one(&h.force_pool)
        .await
        .unwrap();
    assert!(claimed.is_some());
    assert_eq!(run_due(&h).await, 0);
    assert_eq!(overdue(&h).await, [org], "and is not forgotten");
    an_hour_later(&owner, org).await;
    assert_eq!(run_due(&h).await, 1);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn more_audit_rows_than_the_log_volume_holds_wait_for_a_person(owner: PgPool) {
    let h = Harness::new(&owner).await;
    let admin = seed_platform_admin(&owner).await;
    let org = due_company(&owner, &h, admin, "audited").await;
    // A hold stops the erasure itself, so only the check before it is under test.
    let hold: Uuid = sqlx::query_scalar("SELECT audit_legal_hold_place($1,'CASE','order','Court order 8',$2,repeat('a',32)::char(32),repeat('b',16)::char(16),now())")
        .bind(org).bind(admin.as_uuid()).fetch_one(&owner).await.unwrap();
    let request: Uuid =
        sqlx::query_scalar("SELECT id FROM tenant_erase_requests WHERE target_org_id = $1")
            .bind(org)
            .fetch_one(&owner)
            .await
            .unwrap();
    for (rows, refusal) in [
        (100_000_i64, "blocked_legal_hold"),
        (100_001, "storage_check"),
    ] {
        let mut tx = owner.begin().await.unwrap();
        sqlx::query("SET LOCAL session_replication_role = replica")
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO audit_events (org_id, action, target_type, target_id, trace_id, span_id, occurred_at)
             SELECT $1, 'test.many', 'employee', n::text, repeat('a', 32), repeat('b', 16), now()
               FROM generate_series(1, $2 - (SELECT count(*) FROM audit_events WHERE org_id = $1)) n",
        )
        .bind(org)
        .bind(rows)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        sqlx::query("SELECT platform_run_tenant_erase($1)")
            .bind(request)
            .execute(&h.force_pool)
            .await
            .unwrap();
        assert_eq!(failure(&h, org).await.as_deref(), Some(refusal), "{rows}");
    }
    sqlx::query("SELECT audit_legal_hold_release($1,'closed',$2,repeat('c',32)::char(32),repeat('d',16)::char(16),now())")
        .bind(hold).bind(admin.as_uuid()).execute(&owner).await.unwrap();
    assert_eq!(run_due(&h).await, 0);
    assert_eq!(overdue(&h).await, [org], "our staff are told");
    assert!(org_exists(&owner, org).await);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_large_company_may_take_longer_than_the_command_role_allows(owner: PgPool) {
    let h = Harness::new(&owner).await;
    let admin = seed_platform_admin(&owner).await;
    let org = due_company(&owner, &h, admin, "large").await;
    sqlx::raw_sql(
        "CREATE FUNCTION slow() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM pg_sleep(3); RETURN OLD; END $$;
         CREATE TRIGGER slow BEFORE DELETE ON users FOR EACH ROW EXECUTE FUNCTION slow();",
    )
    .execute(&owner)
    .await
    .unwrap();
    let limited = PgPoolOptions::new()
        .max_connections(1)
        .after_connect(|conn, _| {
            Box::pin(async move {
                sqlx::raw_sql(
                    "SET ROLE console_platform_force_cmd; SET statement_timeout = '1s'; SET transaction_timeout = '1500ms'",
                )
                .execute(conn)
                .await?;
                Ok(())
            })
        })
        .connect_with(owner.connect_options().as_ref().clone())
        .await
        .unwrap();
    // Signing in and confirming with a passkey take this lock on the account.
    let operator_signs_in = async {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        sqlx::query("SELECT id FROM users WHERE id = $1 FOR NO KEY UPDATE NOWAIT")
            .bind(admin.as_uuid())
            .execute(&owner)
            .await
    };
    let (erased, signed_in) = tokio::join!(
        PlatformProvisioner::run_due_tenant_erases(&limited),
        operator_signs_in
    );
    signed_in.expect("an operator can sign in while an erasure runs");
    assert_eq!(erased.unwrap(), 1);
    assert!(!org_exists(&owner, org).await);
    let after: (String, String) = sqlx::query_as(
        "SELECT current_setting('statement_timeout'), current_setting('transaction_timeout')",
    )
    .fetch_one(&limited)
    .await
    .unwrap();
    assert_eq!(after, ("1s".to_owned(), "1500ms".to_owned()));
}
