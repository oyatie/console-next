// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a run may leave to another run: only days that the other run lists or asks about itself.
use super::moved::{LONG_AGO, days};
use super::shop::{Person, Shop, Site, shop};
use super::*;

const MARCH: Date = date!(2027 - 03 - 01);

const fn from(day: u8) -> PeriodRule {
    PeriodRule {
        start_day: PeriodStart::Day(day),
        month_offset: 0,
    }
}

impl Shop {
    /// Another group of the employer, whose own months begin on `start`, and what it is called.
    async fn group_from(&self, site: Site, start: PeriodStart) -> (Uuid, String) {
        let group = self.group(site).await;
        let start = match start {
            PeriodStart::First => json!("FIRST"),
            PeriodStart::Day(day) => json!(day),
        };
        // rls-arming: ok owner seeds the group's own calendar.
        let name = sqlx::query_scalar(
            "UPDATE pay_groups SET base_period=jsonb_build_object('start_day',$2::jsonb,'month_offset',0) WHERE id=$1 RETURNING name",
        )
        .bind(group)
        .bind(start)
        .fetch_one(&self.pool)
        .await
        .unwrap();
        (group, name)
    }

    /// Moves the person as an administrator does.
    async fn move_to(&self, person: &Person, from: Uuid, to: Uuid, since: &str) {
        let body = json!({"pay_group_id": to, "employee_id": person.employee,
            "effective_from": since, "expected_pay_group_id": from});
        let path = "/api/v1/payroll/pay-group-memberships";
        let (status, read) =
            send(&self.rt, &self.keys, "POST", path, &self.token, Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{read}");
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_line_an_open_run_will_drop_lists_nobody(pool: PgPool) {
    let shop = shop(pool).await;
    for (since, month, assessed, unpaid) in [
        ("2027-01-01", JANUARY, "2027-01", "2027-01-15"),
        ("2027-02-01", FEBRUARY, "2027-02", "2027-02-15"),
        ("2027-03-01", MARCH, "2027-03", "2027-03-15"),
    ] {
        let site = shop.site().await;
        let (groups, colleagues) = shop.groups(site).await;
        let person = shop.person(site, LONG_AGO, None).await;
        shop.assign(&person, groups[0], LONG_AGO, None).await;
        let before = month.previous_day().unwrap().replace_day(1).unwrap();
        shop.run(site, groups[0], before, THIS_MONTH, 25).await;
        let open = shop.open_run(site, groups[0], month, THIS_MONTH, 25).await;
        assert!(shop.listed(&open).await.contains(&person.employee));
        shop.move_to(&person, groups[0], groups[1], since).await;

        let next = shop.run(site, groups[1], month, sixteenth(-1), 25).await;
        let (status, detail) = shop.pay(&next, &[colleagues[1]], assessed).await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        let asked = [(json!(person.employee), days(since, unpaid), json!("OPEN"))];
        assert_eq!(shop.asked(&next).await, asked);

        shop.close(&open).await;
        assert_eq!(shop.listed(&open).await, [colleagues[0]]);
        shop.call("POST", &next, "/calculate", None).await;
        assert_eq!(shop.asked(&next).await, asked);
    }
}

/// Someone who left a group and came back within its month is taken off its run at the close.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_open_run_that_someone_came_back_to_asks_once_it_drops_them(pool: PgPool) {
    let shop = shop(pool).await;
    let site = shop.site().await;
    let (groups, colleagues) = shop.groups(site).await;
    let person = shop.person(site, LONG_AGO, None).await;
    shop.assign(&person, groups[0], LONG_AGO, None).await;
    shop.run(site, groups[0], DECEMBER, THIS_MONTH, 25).await;
    let open = shop
        .open_run(site, groups[0], JANUARY, THIS_MONTH, 25)
        .await;
    shop.move_to(&person, groups[0], groups[1], "2027-01-01")
        .await;
    shop.move_to(&person, groups[1], groups[0], "2027-01-10")
        .await;
    let other = shop.run(site, groups[1], JANUARY, sixteenth(-1), 25).await;
    let (status, detail) = shop.pay(&other, &[colleagues[1]], "2027-01").await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(shop.asked(&other).await, []);
    // Gone before they came back, they are not on that run either: nobody else would ask.
    let exit = "UPDATE employees SET exit_on=$2,employment_status=CASE WHEN $2 IS NULL THEN 'ACTIVE' ELSE 'EXITED' END WHERE id=$1";
    for (left, asked) in [
        (
            Some(date!(2027 - 01 - 05)),
            vec![days("2027-01-01", "2027-01-05")],
        ),
        (None, vec![]),
    ] {
        // rls-arming: ok owner records the exit and takes it back.
        sqlx::query(exit)
            .bind(person.employee)
            .bind(left)
            .execute(&shop.pool)
            .await
            .unwrap();
        shop.call("POST", &other, "/calculate", None).await;
        let found = shop.asked(&other).await.into_iter();
        assert_eq!(Vec::from_iter(found.map(|(_, days, _)| days)), asked);
    }

    shop.close(&open).await;
    let (status, detail) = shop.pay(&open, &[colleagues[0]], "2027-01").await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let month = days("2027-01-01", "2027-01-31");
    let asked = [(json!(person.employee), month, json!("OPEN"))];
    assert_eq!(shop.asked(&open).await, asked);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_wait_ends_with_the_other_groups_own_month(pool: PgPool) {
    let shop = shop(pool).await;
    let first = PeriodStart::First;
    let mid = PeriodStart::Day(16);
    let late = PeriodStart::Day(28);
    // The groups they were in before with the day each was left, the run that misses them, the
    // days left to each of those groups and the days that no run will list.
    for (case, stays, run, awaited, unlisted) in [
        (
            "a month of 28 days",
            vec![(first, MARCH)],
            (MARCH, sixteenth(-1)),
            vec![("2027-02-16", "2027-02-28", 0)],
            Some(("2027-03-01", "2027-03-15")),
        ),
        (
            "from the 16th",
            vec![(mid, date!(2027 - 02 - 16))],
            (FEBRUARY, THIS_MONTH),
            vec![("2027-02-01", "2027-02-15", 0)],
            Some(("2027-02-16", "2027-02-28")),
        ),
        (
            "from the 28th, over a month of 28 days",
            vec![(late, date!(2027 - 03 - 10))],
            (MARCH, THIS_MONTH),
            vec![("2027-03-01", "2027-03-27", 0)],
            Some(("2027-03-28", "2027-03-31")),
        ),
        (
            "left on the last day of its month",
            vec![(late, date!(2027 - 02 - 28))],
            (FEBRUARY, from(10)),
            vec![("2027-02-10", "2027-02-27", 0)],
            Some(("2027-02-28", "2027-03-09")),
        ),
        (
            "two moves, one calendar",
            vec![(first, JANUARY), (first, date!(2027 - 01 - 05))],
            (JANUARY, sixteenth(-1)),
            vec![
                ("2026-12-16", "2026-12-31", 0),
                ("2027-01-01", "2027-01-15", 1),
            ],
            None,
        ),
        // The first group's January lists them for the whole month.
        (
            "two moves, two calendars",
            vec![(first, date!(2027 - 01 - 05)), (mid, date!(2027 - 01 - 10))],
            (JANUARY, THIS_MONTH),
            vec![("2027-01-01", "2027-01-31", 0)],
            None,
        ),
    ] {
        let site = shop.site().await;
        let last = shop.group(site).await;
        let colleague = shop.person(site, LONG_AGO, None).await;
        shop.assign(&colleague, last, LONG_AGO, None).await;
        let person = shop.person(site, LONG_AGO, None).await;
        let (mut since, mut names) = (LONG_AGO, Vec::new());
        for (start, until) in stays {
            let (group, name) = shop.group_from(site, start).await;
            shop.assign(&person, group, since, Some(until)).await;
            since = until;
            names.push(name);
        }
        shop.assign(&person, last, since, None).await;
        let run = shop.run(site, last, run.0, run.1, 25).await;
        assert_eq!(shop.listed(&run).await, [colleague.employee], "{case}");
        let month = run.period.1.to_string();
        let (status, detail) = shop.pay(&run, &[colleague.employee], &month[..7]).await;
        assert_eq!(status, StatusCode::OK, "{case}: {detail}");

        let mut wanted = unlisted.map_or(json!({}), |(from, to)| days(from, to));
        wanted["awaited_days"] = awaited
            .iter()
            .map(|&(from, to, of)| json!({"from": from, "to": to, "pay_group": names[of]}))
            .collect();
        let wanted = [(json!(person.employee), wanted, json!("OPEN"))];
        assert_eq!(shop.asked(&run).await, wanted, "{case}");
    }
}

/// A run without a pay group lists its people once it is closed. A run of another employer and a
/// voided run never do.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_closed_run_without_a_pay_group_lists_its_people(pool: PgPool) {
    let shop = shop(pool).await;
    let site = shop.site().await;
    let (groups, colleagues) = shop.groups(site).await;
    let person = shop.person(site, LONG_AGO, None).await;
    shop.assign(&person, groups[0], LONG_AGO, Some(JANUARY))
        .await;
    shop.assign(&person, groups[1], JANUARY, None).await;
    shop.run(site, groups[0], DECEMBER, THIS_MONTH, 25).await;
    let january = shop.run(site, groups[1], JANUARY, sixteenth(-1), 25).await;
    let (status, detail) = shop.pay(&january, &[colleagues[1]], "2027-01").await;
    assert_eq!(status, StatusCode::OK, "{detail}");

    let missed = days("2027-01-01", "2027-01-15");
    let elsewhere = shop.group(shop.site().await).await;
    let mut found = Vec::new();
    for (group, status) in [
        (None, "STAGED"),
        (None, "ATTENDANCE_CLOSED"),
        (Some(elsewhere), "ATTENDANCE_CLOSED"),
        (None, "VOID"),
    ] {
        // rls-arming: ok owner seeds another run with a line of the person.
        let other: Uuid = sqlx::query_scalar("INSERT INTO payroll_draft_runs (org_id,pay_group_id,kind,attribution_month,pay_date,period_start,period_end,variable_period_start,variable_period_end,source_label,status) \
             SELECT r.org_id,$2,g.kind,g.attribution_month,g.pay_date,'2027-01-01','2027-01-31',g.variable_period_start,g.variable_period_end,gen_random_uuid()::text,$3 \
             FROM payroll_draft_runs r LEFT JOIN payroll_draft_runs g ON g.id=r.id AND $2::uuid IS NOT NULL WHERE r.id=$1 RETURNING id")
            .bind(january.id).bind(group).bind(status).fetch_one(&shop.pool).await.unwrap();
        sqlx::query("INSERT INTO payroll_draft_lines (org_id,run_id,employee_id,employee_source_key,employee_display_name,employee_company,calculation_status) \
             VALUES ($1,$2,$3,'line','Alice','A','READY_FOR_REVIEW')")
            .bind(shop.org.as_uuid()).bind(other).bind(person.employee).execute(&shop.pool).await.unwrap();
        shop.call("POST", &january, "/calculate", None).await;
        found.push(shop.asked(&january).await);
        sqlx::query("DELETE FROM payroll_draft_lines WHERE run_id=$1")
            .bind(other)
            .execute(&shop.pool)
            .await
            .unwrap();
    }
    let asked = vec![(json!(person.employee), missed, json!("OPEN"))];
    assert_eq!(found, [asked.clone(), vec![], asked.clone(), asked]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn days_missed_since_the_calculation_stop_the_submission(pool: PgPool) {
    let shop = shop(pool).await;
    let site = shop.site().await;
    let group = shop.group(site).await;
    let colleague = shop.person(site, LONG_AGO, None).await.employee;
    let december = shop.run(site, group, DECEMBER, THIS_MONTH, 25).await;
    let (status, detail) = shop.pay(&december, &[colleague], "2026-12").await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(shop.asked(&december).await, []);
    let late = shop.person(site, date!(2026 - 12 - 11), None).await;

    let submit = format!("/api/v1/payroll/runs/{}/submit", december.id);
    let sent = send(&shop.rt, &shop.keys, "POST", &submit, &shop.token, None).await;
    assert_eq!(sent.0, StatusCode::CONFLICT, "{}", sent.1);
    assert_eq!(sent.1["error"]["code"], "days_not_listed", "{}", sent.1);
    // The calculation it is sent back to asks about them.
    shop.call("POST", &december, "/calculate", None).await;
    let missed = days("2026-12-11", "2026-12-31");
    let asked = [(json!(late.employee), missed, json!("OPEN"))];
    assert_eq!(shop.asked(&december).await, asked);
    shop.decide(&december, json!({"action": "CONFIRM"})).await;
    shop.call("POST", &december, "/submit", None).await;
}
