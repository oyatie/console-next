// SPDX-License-Identifier: LicenseRef-Proprietary
//! A workplace's close has no lock of its own, whatever else locks the month: only the server can
//! say that nothing does.
use tracing::instrument::WithSubscriber;

use super::{queries::Queries, *};

async fn branch(pool: &PgPool, person: &str) -> Uuid {
    sqlx::query_scalar("SELECT home_branch_id FROM employees WHERE id=$1::uuid")
        .bind(person)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn close(pool: &PgPool, admin: &Ctx, branch: Uuid, month: &str) {
    sqlx::query("INSERT INTO attendance_month_closes(org_id,month,checks,attested_by,branch_id) VALUES($1,($2||'-01')::date,$4,$3,$5)")
        .bind(admin.org)
        .bind(month)
        .bind(admin.user.as_uuid())
        .bind(json!({"open_exceptions":0,"pending_leave":0,"already_closed":false}))
        .bind(branch)
        .execute(pool)
        .await
        .unwrap();
}

/// A pay group of `company`, locked over each of `periods`.
async fn pay_group(pool: &PgPool, admin: &Ctx, company: Uuid, periods: &[(String, String)]) {
    let group: Uuid = sqlx::query_scalar("INSERT INTO pay_groups (org_id,id,legal_entity_id,name,pay_date_rule,base_period,variable_period,proration,channel,sensitive,pay_basis_allowed) VALUES ($1,gen_random_uuid(),$2,'Pay '||left(gen_random_uuid()::text,8),'{\"day\":\"LAST_DAY\",\"month_offset\":0,\"non_business_day\":\"PREVIOUS\"}','{\"start_day\":\"FIRST\",\"month_offset\":0}','{\"start_day\":16,\"month_offset\":-1}','CALENDAR_DAYS','ATTESTATION_ONLY',false,ARRAY['MONTHLY']) RETURNING id")
        .bind(admin.org).bind(company).fetch_one(pool).await.unwrap();
    for (start, end) in periods {
        sqlx::query("INSERT INTO period_locks (org_id,domain,pay_group_id,period_start,period_end,reason,locked_by) VALUES ($1,'payroll',$2,$3::date,$4::date,'payroll attendance close',$5)")
            .bind(admin.org).bind(group).bind(start).bind(end).bind(admin.user.as_uuid()).execute(pool).await.unwrap();
    }
}

async fn companies(pool: &PgPool, admin: &Ctx) -> (Uuid, Uuid) {
    let own = sqlx::query_scalar("SELECT legal_entity_id FROM workplaces WHERE org_id=$1")
        .bind(admin.org)
        .fetch_one(pool)
        .await
        .unwrap();
    let other = sqlx::query_scalar("INSERT INTO legal_entities (org_id,id,biz_kind,created_change_mode) VALUES ($1,gen_random_uuid(),'CORPORATION','MIGRATION') RETURNING id")
        .bind(admin.org).fetch_one(pool).await.unwrap();
    (own, other)
}

/// Whether the close list says of the workplace's close of `month` that no period lock covers it.
async fn no_period_lock(admin: &Ctx, branch: Uuid, month: &str) -> bool {
    let path = format!("/api/v1/attendance/closes?month={month}&branch_id={branch}");
    let (status, board) = admin.call("GET", &path, None).await;
    assert_eq!(status, StatusCode::OK, "{board}");
    let own = &board["items"][0];
    assert_eq!(own["branch_scope"], json!(branch), "{board}");
    assert!(own["close"]["period_lock_id"].is_null(), "{board}");
    own.get("no_period_lock").is_some_and(|none| *none == true)
}

/// The page tells who may do it to lock the month first. That lock is refused beside any other
/// lock of these days, so the advice and the refusal go by the same rule.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_month_said_to_have_no_period_lock_can_be_locked_and_no_other_can(pool: PgPool) {
    let (admin, people) = world(&pool).await;
    let branch = branch(&pool, &people[0]).await;
    let (own, other) = companies(&pool, &admin).await;
    for (case, month, last, lock, relocks_in, free) in [
        ("no lock at all", "2026-01", 31, None, None, true),
        (
            "the company's pay group",
            "2026-02",
            28,
            Some((own, "2026-02-16", "2026-02-28")),
            None,
            false,
        ),
        (
            "another company's pay group",
            "2026-03",
            31,
            Some((other, "2026-03-16", "2026-03-31")),
            None,
            false,
        ),
        (
            "ends on the first day",
            "2026-05",
            31,
            Some((own, "2026-04-16", "2026-05-01")),
            None,
            false,
        ),
        (
            "ends the day before",
            "2026-07",
            31,
            Some((own, "2026-06-16", "2026-06-30")),
            None,
            true,
        ),
        (
            "starts on the last day",
            "2026-08",
            31,
            Some((own, "2026-08-31", "2026-09-15")),
            None,
            false,
        ),
        (
            "starts the day after",
            "2026-10",
            31,
            Some((own, "2026-11-01", "2026-11-15")),
            None,
            true,
        ),
        (
            "unlocked",
            "2026-12",
            31,
            Some((own, "2026-12-16", "2026-12-31")),
            Some(14_400.0),
            true,
        ),
        (
            "locked again by the clock",
            "2027-02",
            28,
            Some((own, "2027-02-16", "2027-02-28")),
            Some(0.001),
            false,
        ),
    ] {
        close(&pool, &admin, branch, month).await;
        if let Some((company, start, end)) = lock {
            pay_group(&pool, &admin, company, &[(start.into(), end.into())]).await;
            if let Some(seconds) = relocks_in {
                sqlx::query("UPDATE period_locks SET unlocked_at=now(), unlocked_by=$2, unlock_reason='Late record', unlock_reason_code='RETRO_CORRECTION', relock_at=now()+make_interval(secs=>$3), unlock_step_up_assertion_id=gen_random_uuid(), unlock_review_required=true WHERE org_id=$1 AND period_start=$4::date")
                    .bind(admin.org).bind(admin.user.as_uuid()).bind(seconds).bind(start).execute(&pool).await.unwrap();
            }
        }
        assert_eq!(no_period_lock(&admin, branch, month).await, free, "{case}");
        let path = format!(
            "/api/v1/attendance/people/{}/month?month={month}",
            people[0]
        );
        let state = async || admin.call("GET", &path, None).await.1["month_state"].clone();
        // A pay group's lock is not the one behind the close: no unlock of it opens the month.
        let mut closed = json!({"state": "CLOSED", "lock_id": null});
        if free {
            closed["no_period_lock"] = json!(true);
        }
        assert_eq!(state().await, closed, "{case}");
        let body = json!({"domain": "payroll", "periodStart": format!("{month}-01"), "periodEnd": format!("{month}-{last}"), "reason": "Attendance close"});
        let (status, made) = admin.call("POST", "/api/v1/period-locks", Some(body)).await;
        let taken = if free {
            StatusCode::CREATED
        } else {
            StatusCode::CONFLICT
        };
        assert_eq!(status, taken, "{case}: {made}");
        assert!(!no_period_lock(&admin, branch, month).await, "{case}");
        if free {
            assert_eq!(state().await["lock_id"], made["id"], "{case}");
        }
    }
}

fn reads(person: &str, branch: Uuid) -> [String; 5] {
    let of = format!("/api/v1/attendance/people/{person}");
    [
        format!("/api/v1/attendance/closes?month=2026-09&branch_id={branch}"),
        "/api/v1/attendance/month?month=2026-09".into(),
        "/api/v1/attendance/days?date=2026-09-10".into(),
        format!("{of}/month?month=2026-09"),
        format!("{of}/overtime-decisions?work_date=2026-09-10"),
    ]
}

/// Whether a pay group is locked is for the period locks page, and so is who may read it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn only_who_may_lock_a_month_reads_that_nothing_locks_it(pool: PgPool) {
    let (admin, people) = world(&pool).await;
    let branch = branch(&pool, &people[0]).await;
    close(&pool, &admin, branch, "2026-09").await;
    let account = support::add_user(&pool, admin.org, &["MEMBER"]).await;
    let (org, by, to) = (admin.org, admin.user, account);
    let role = format!(
        "WITH role AS (INSERT INTO access_roles (org_id,id,name_ko,status,version,created_by) VALUES ('{org}',gen_random_uuid(),'Attendance desk','ACTIVE',1,'{by}') RETURNING id) \
         INSERT INTO access_role_versions (org_id,role_id,version,name_ko,status,change_mode,created_by) SELECT '{org}',id,1,'Attendance desk','ACTIVE','SETUP','{by}' FROM role; \
         INSERT INTO access_role_lines (org_id,role_id,version,domain,levels) SELECT org_id,role_id,1,domain,levels FROM access_role_versions, (VALUES ('hr_basic',ARRAY['view']),('attendance',ARRAY['view','approve'])) l(domain,levels) WHERE name_ko='Attendance desk'; \
         INSERT INTO access_grants (org_id,account_id,role_id,scope_kind,valid_from,effective_in_setup,change_mode,reason_code,granted_by) SELECT org_id,'{to}',role_id,'TENANT',now()-interval '1 day',true,'SETUP','TEST','{by}' FROM access_role_versions WHERE name_ko='Attendance desk';",
    );
    sqlx::raw_sql(sqlx::AssertSqlSafe(role))
        .execute(&pool)
        .await
        .unwrap();
    let reader = ctx(&pool, admin.org, account, &["MEMBER"], None).await;
    let (status, _) = reader.call("GET", "/api/v1/period-locks", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    for path in reads(&people[0], branch) {
        for (who, told) in [(&admin, true), (&reader, false)] {
            let (status, page) = who.call("GET", &path, None).await;
            assert_eq!(status, StatusCode::OK, "{path}: {page}");
            let page = page.to_string();
            assert_eq!(
                page.contains("no_period_lock\":true"),
                told,
                "{path}: {page}"
            );
            assert_eq!(page.contains("no_period_lock"), told, "{path}: {page}");
        }
    }
}

/// The rows each request read from the database, over a month one workplace has closed.
async fn rows_read(admin: &Ctx, person: &str, branch: Uuid) -> Vec<(String, u64)> {
    let cell = json!({"employee_id": person, "work_date": "2026-09-10", "value": "9-18"});
    let save = json!({"cells": [cell], "source": "MANUAL", "evidence": {"kind": "PAPER_SHEET"}});
    let write = ("/api/v1/attendance/entries".to_owned(), Some(save));
    let mut out = Vec::new();
    for (path, body) in reads(person, branch)
        .map(|path| (path, None))
        .into_iter()
        .chain([write])
    {
        let queries = Queries::default();
        let (method, expected) = match body {
            None => ("GET", StatusCode::OK),
            Some(_) => ("POST", StatusCode::UNPROCESSABLE_ENTITY),
        };
        let (status, page) = admin
            .call(method, &path, body)
            .with_subscriber(queries.clone())
            .await;
        assert_eq!(status, expected, "{path}: {page}");
        let mut rows = 0;
        for statement in queries.statements() {
            let returned = statement.split("rows_returned=").nth(1).unwrap();
            rows += returned
                .split_whitespace()
                .next()
                .unwrap()
                .parse::<u64>()
                .unwrap();
        }
        assert!(rows > 0, "{path}: no statement was seen");
        out.push((path, rows));
    }
    out
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn five_years_of_pay_group_locks_cost_no_more_rows_than_one(pool: PgPool) {
    let (admin, people) = world(&pool).await;
    let branch = branch(&pool, &people[0]).await;
    close(&pool, &admin, branch, "2026-09").await;
    let (own, _) = companies(&pool, &admin).await;
    let year = |year: i32| -> Vec<_> {
        let month = |m| (format!("{year}-{m:02}-01"), format!("{year}-{m:02}-28"));
        (1..=12).map(month).collect()
    };
    pay_group(&pool, &admin, own, &year(2026)).await;
    // Read once before, so that nothing is counted that only a first request loads.
    rows_read(&admin, &people[0], branch).await;
    let one = rows_read(&admin, &people[0], branch).await;
    pay_group(
        &pool,
        &admin,
        own,
        &(2022..=2025).flat_map(year).collect::<Vec<_>>(),
    )
    .await;
    assert_eq!(rows_read(&admin, &people[0], branch).await, one);
}
