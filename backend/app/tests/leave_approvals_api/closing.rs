// SPDX-License-Identifier: LicenseRef-Proprietary
//! An approval against a month being closed, and the order in which it and the writers it can meet
//! take their locks.
use crate::{support::call_json, world::*};
use console_kernel_core::OrgId;
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use time::macros::date;
use uuid::Uuid;

async fn run(tx: &mut Transaction<'_, Postgres>, sql: &'static str) {
    sqlx::query(sql)
        .bind(OrgId::one().as_uuid())
        .execute(tx.as_mut())
        .await
        .unwrap();
}

/// Sends `request` against the locks `held` has. Once it waits for one of them, `held` runs `then`,
/// which must not wait for anything `request` has, and commits.
async fn meets(
    w: &World,
    mut held: Transaction<'_, Postgres>,
    request: impl Future<Output = (StatusCode, Value)>,
    then: &'static str,
) -> (StatusCode, Value) {
    let other = async {
        let waiting = async {
            while !sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (SELECT 1 FROM pg_stat_activity \
                  WHERE datname = current_database() AND wait_event_type = 'Lock')",
            )
            .fetch_one(&w.owner)
            .await
            .unwrap()
            {}
        };
        tokio::time::timeout(std::time::Duration::from_secs(30), waiting)
            .await
            .expect("the request never waited");
        sqlx::query("SET LOCAL lock_timeout = '1s'")
            .execute(held.as_mut())
            .await
            .unwrap();
        run(&mut held, then).await;
        held.commit().await.unwrap();
    };
    tokio::join!(request, other).0
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_approval_waits_for_a_close_under_way_and_then_refuses(owner: PgPool) {
    let w = world(owner).await;
    let org = *OrgId::one().as_uuid();
    for (key, person, day, close) in [
        (
            "month",
            &w.requester,
            "2026-07-06",
            "INSERT INTO attendance_month_closes (org_id, branch_id, month, checks, attested_by) \
             SELECT r.org_id, r.branch_id, '2026-07-01', '{}', r.requester_user_id FROM leave_requests r WHERE r.org_id = $1",
        ),
        (
            "payroll",
            &w.teammate,
            "2026-08-03",
            "INSERT INTO period_locks (org_id, domain, period_start, period_end, reason) \
             VALUES ($1, 'payroll', '2026-08-01', '2026-08-31', 'Closed')",
        ),
    ] {
        let id = w.request(person, day, day, None).await;
        let seen = w.open(&w.lead, &id).await;
        assert_eq!(seen["decision_refusal"], Value::Null, "{key}");
        let mut closing = w.owner.begin().await.unwrap();
        if key == "month" {
            console_platform_db::period_lock::lock_attendance_month(
                &mut closing,
                org,
                date!(2026 - 07 - 01),
            )
            .await
            .unwrap();
        } else {
            console_platform_db::lock_period_lock_key(
                &mut closing,
                console_platform_db::PeriodLockDomain::Payroll,
                org,
            )
            .await
            .unwrap();
        }
        let approval = w.decide(&w.lead, &id, &seen, "APPROVE", "");
        let (status, body) = meets(&w, closing, approval, close).await;
        assert_eq!(
            (status, code(&body)),
            (StatusCode::CONFLICT, "leave_period_closed"),
            "{key}: {body}"
        );
        assert_eq!(w.status(&id).await, ("pending".into(), 0), "{key}");
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_approval_takes_the_person_then_the_months_then_the_payroll_key(owner: PgPool) {
    let w = world(owner).await;
    let org = *OrgId::one().as_uuid();
    let payroll = console_platform_db::PeriodLockDomain::Payroll;

    // A change of the person has them and goes on to the payroll key.
    let id = w
        .request(&w.requester, "2026-07-06", "2026-07-06", None)
        .await;
    let seen = w.open(&w.lead, &id).await;
    let mut change = w.owner.begin().await.unwrap();
    run(
        &mut change,
        "SELECT 1 FROM employees WHERE org_id = $1 AND name = 'Requester' FOR NO KEY UPDATE",
    )
    .await;
    let (status, body) = meets(
        &w,
        change,
        w.decide(&w.lead, &id, &seen, "APPROVE", ""),
        "SELECT pg_advisory_xact_lock(hashtextextended('attendance-close-v1|' || $1 || '|2026-07-01', 0)), \
                pg_advisory_xact_lock(hashtextextended('console.period-lock|payroll|' || $1, 0))",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // An attendance write has the month and the payroll key and goes on to a row that names the person.
    let id = w
        .request(&w.requester, "2026-07-08", "2026-07-08", None)
        .await;
    let seen = w.open(&w.lead, &id).await;
    let mut write = w.owner.begin().await.unwrap();
    console_platform_db::period_lock::lock_attendance_month(&mut write, org, date!(2026 - 07 - 01))
        .await
        .unwrap();
    console_platform_db::lock_period_lock_key(&mut write, payroll, org)
        .await
        .unwrap();
    let (status, body) = meets(
        &w,
        write,
        w.decide(&w.lead, &id, &seen, "APPROVE", ""),
        "SELECT 1 FROM employees WHERE org_id = $1 AND name = 'Requester' FOR KEY SHARE",
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_substitute_is_locked_before_their_day_as_an_approval_locks_them(owner: PgPool) {
    let w = world(owner).await;
    let covered: Uuid = one(
        &w.owner,
        "SELECT id FROM employees WHERE org_id = $1 AND name = 'Teammate'",
    )
    .await;
    let (worker, branch): (Uuid, Uuid) =
        sqlx::query_as("SELECT id, home_branch_id FROM employees WHERE name = 'Requester'")
            .fetch_one(&w.owner)
            .await
            .unwrap();
    let mut approval = w.owner.begin().await.unwrap();
    run(
        &mut approval,
        "SELECT 1 FROM employees WHERE org_id = $1 AND name = 'Requester' FOR NO KEY UPDATE",
    )
    .await;
    let body = json!({
        "site": "HQ", "branch_id": branch, "role": "Front desk",
        "cover_date": "2026-07-06", "from_minutes": 540, "to_minutes": 1080,
        "covered_employee_id": covered, "reason_kind": "APPROVED_LEAVE", "worker_employee_id": worker,
    });
    // How the assignment ends is not the point: this worker has no employment profile.
    meets(
        &w,
        approval,
        async {
            let key = Uuid::new_v4().to_string();
            let path = "/api/v1/attendance/substitutions";
            let headers = [("idempotency-key", key.as_str())];
            let answer = call_json(
                w.app.clone(),
                "POST",
                path,
                Some(&w.lead),
                Some(body),
                &headers,
            )
            .await;
            (answer.0, answer.2)
        },
        "SELECT public.console_employee_day_eligibility_lock($1, e.id, '2026-07-06') \
           FROM employees e WHERE e.org_id = $1 AND e.name = 'Requester'",
    )
    .await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_close_counts_where_the_person_works_on_the_day(owner: PgPool) {
    let w = world(owner).await;
    let first = w
        .request(&w.requester, "2026-07-06", "2026-07-06", None)
        .await;
    let second = w
        .request(&w.requester, "2026-07-07", "2026-07-07", None)
        .await;
    let close = "INSERT INTO attendance_month_closes (org_id, branch_id, month, checks, attested_by) \
         SELECT b.org_id, b.id, '2026-07-01', '{}', u.id FROM branches b JOIN users u ON u.org_id = b.org_id AND u.display_name = 'TeamLead' \
          WHERE b.org_id = $1 AND NOT EXISTS (SELECT 1 FROM attendance_month_closes c WHERE c.branch_id = b.id)";
    // The workplace they worked at closes July, and they move to another one from 1 July.
    set(&w.owner, close).await;
    for sql in crate::moved::TRANSFER {
        assert_eq!(
            w.open(&w.lead, &first).await["decision_refusal"],
            "leave_period_closed"
        );
        set(&w.owner, sql).await;
    }
    let seen = w.open(&w.lead, &first).await;
    let (status, body) = w.decide(&w.lead, &first, &seen, "APPROVE", "").await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // Once the new one has closed July too, nothing more is approved in it.
    set(&w.owner, close).await;
    let seen = w.open(&w.lead, &second).await;
    assert_eq!(seen["decision_refusal"], "leave_period_closed");
    let (status, body) = w.decide(&w.lead, &second, &seen, "APPROVE", "").await;
    assert_eq!(
        (status, code(&body)),
        (StatusCode::CONFLICT, "leave_period_closed")
    );
}

/// The one legal entity pays by a group called `name`.
pub(crate) async fn pay(w: &World, name: &str) {
    sqlx::query("INSERT INTO pay_groups (org_id, id, legal_entity_id, name, pay_date_rule, base_period, variable_period, proration, channel, sensitive, pay_basis_allowed) \
        SELECT org_id, gen_random_uuid(), id, $2, '{\"day\":\"LAST_DAY\",\"month_offset\":0,\"non_business_day\":\"PREVIOUS\"}', \
               '{\"start_day\":\"FIRST\",\"month_offset\":0}', '{\"start_day\":\"FIRST\",\"month_offset\":0}', 'CALENDAR_DAYS', 'ATTESTATION_ONLY', false, '{MONTHLY}' \
          FROM legal_entities WHERE org_id = $1")
        .bind(OrgId::one().as_uuid()).bind(name).execute(&w.owner).await.unwrap();
}

/// `group` pays the person called `name` from one day until before another.
pub(crate) async fn place(w: &World, name: &str, group: &str, from: &str, until: Option<&str>) {
    sqlx::query("INSERT INTO employee_pay_group_assignments (org_id, employee_id, pay_group_id, effective_from, effective_to_exclusive) \
        SELECT g.org_id, e.id, g.id, $4::text::date, $5::text::date FROM pay_groups g JOIN employees e ON e.org_id = g.org_id AND e.name = $2 WHERE g.org_id = $1 AND g.name = $3")
        .bind(OrgId::one().as_uuid()).bind(name).bind(group).bind(from).bind(until).execute(&w.owner).await.unwrap();
}

/// Payroll of July is locked for the one group there is so far.
pub(crate) const LOCK_JULY: &str = "INSERT INTO period_locks (org_id, domain, pay_group_id, period_start, period_end, reason) \
     SELECT org_id, 'payroll', id, '2026-07-01', '2026-07-31', 'Closed' FROM pay_groups WHERE org_id = $1";

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_lock_of_the_only_pay_group_closes_the_days_of_everybody(owner: PgPool) {
    let w = world(owner).await;
    let id = w
        .request(&w.requester, "2026-07-06", "2026-07-06", None)
        .await;
    pay(&w, "Monthly").await;
    set(&w.owner, LOCK_JULY).await;
    // Nobody has a row in it: there is no other group to be in.
    let seen = w.open(&w.lead, &id).await;
    assert_eq!(seen["decision_refusal"], "leave_period_closed");
    let (status, body) = w.decide(&w.lead, &id, &seen, "APPROVE", "").await;
    assert_eq!(
        (status, code(&body)),
        (StatusCode::CONFLICT, "leave_period_closed")
    );
    // Beside a second group nothing says that the locked one pays this person.
    pay(&w, "Daily").await;
    let seen = w.open(&w.lead, &id).await;
    assert_eq!(seen["decision_refusal"], Value::Null);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_locked_pay_group_closes_the_days_a_person_was_in_it(owner: PgPool) {
    let w = world(owner).await;
    let before = w
        .request(&w.requester, "2026-07-06", "2026-07-06", None)
        .await;
    let after = w
        .request(&w.requester, "2026-07-20", "2026-07-20", None)
        .await;
    pay(&w, "Monthly").await;
    set(&w.owner, LOCK_JULY).await;
    pay(&w, "Daily").await;
    place(&w, "Requester", "Monthly", "2026-01-01", Some("2026-07-15")).await;
    place(&w, "Requester", "Daily", "2026-07-15", None).await;
    let refusal = async |id: &str| w.open(&w.lead, id).await["decision_refusal"].clone();
    assert_eq!(refusal(&before).await, "leave_period_closed");
    assert_eq!(
        refusal(&after).await,
        Value::Null,
        "the other group pays it"
    );
}
