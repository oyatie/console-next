// SPDX-License-Identifier: LicenseRef-Proprietary
//! Days that come up once a run is on its way: someone registered or rehired late, whose days are
//! asked about once, by the run itself while it can still change and by the group's next run after.
use super::moved::{LONG_AGO, days};
use super::shop::{Person, Run, Shop, Site, shop};
use super::*;

const LATE: Date = date!(2026 - 12 - 11);

impl Shop {
    pub(super) async fn post(
        &self,
        token: &str,
        run: &Run,
        what: &str,
        mut body: Value,
    ) -> (StatusCode, Value) {
        let path = format!("/api/v1/payroll/runs/{}", run.id);
        let (_, shown) = send(&self.rt, &self.keys, "GET", &path, token, None).await;
        body["expected_version"] = shown["decision_version"].clone();
        let path = format!("{path}/{what}");
        send(&self.rt, &self.keys, "POST", &path, token, Some(body)).await
    }

    /// Someone else who may decide on the runs of this company.
    pub(super) async fn decider(&self) -> String {
        let user = seed_user(&self.pool, self.org, "EXECUTIVE", None).await;
        pay_view::grant_manage(&self.pool, self.org, user, None).await;
        self.keys
            .token(&self.pool, user, self.org, "EXECUTIVE")
            .await
    }

    /// Stands in for the approval of a run nobody asks about any more.
    pub(super) async fn approved(&self, run: &Run) {
        // rls-arming: ok owner stands in for the submission and the approval.
        sqlx::query("UPDATE payroll_draft_runs SET status='APPROVED' WHERE id=$1")
            .bind(run.id)
            .execute(&self.pool)
            .await
            .unwrap();
    }

    async fn employ(&self, person: &Person, site: Site, since: Date) {
        // rls-arming: ok owner records the employment the question reads.
        sqlx::query("INSERT INTO employment_assignments (org_id,employee_id,legal_entity_id,workplace_id,valid_from,cause,command_id) VALUES ($1,$2,$3,$4,$5,'MIGRATION',gen_random_uuid())")
            .bind(self.org.as_uuid()).bind(person.employee).bind(site.entity).bind(site.workplace).bind(since)
            .execute(&self.pool).await.unwrap();
    }

    /// The days the run asks about, by person.
    pub(super) async fn asked_days(&self, run: &Run) -> Vec<(Uuid, Value)> {
        let asked = self.asked(run).await.into_iter();
        asked
            .map(|(who, days, _)| (who.as_str().unwrap().parse().unwrap(), days))
            .collect()
    }

    pub(super) async fn pays(&self, run: &Run, people: &[Uuid], month: &str) {
        let (status, detail) = self.pay(run, people, month).await;
        assert_eq!(status, StatusCode::OK, "{detail}");
    }
}

/// The group someone left pays nothing after they are hired again, so it is not waited for.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_rehire_does_not_wait_for_the_group_they_left(pool: PgPool) {
    let shop = shop(pool).await;
    let gone = date!(2026 - 12 - 06);
    for (case, left, hired, since) in [
        (
            "rehired",
            gone.previous_day(),
            date!(2026 - 12 - 12),
            date!(2026 - 12 - 12),
        ),
        (
            "hired later than recorded",
            None,
            date!(2026 - 12 - 10),
            gone,
        ),
    ] {
        let site = shop.site().await;
        let (groups, _) = shop.groups(site).await;
        let colleague = shop.person(site, LONG_AGO, None).await;
        shop.assign(&colleague, groups[1], LONG_AGO, None).await;
        let person = shop.person(site, LONG_AGO, left).await;
        shop.assign(&person, groups[0], LONG_AGO, Some(gone)).await;
        let run = shop.run(site, groups[1], DECEMBER, sixteenth(-1), 25).await;
        // rls-arming: ok owner records the new hire date and the employment from it.
        sqlx::query(
            "UPDATE employees SET hire_on=$2,exit_on=NULL,employment_status='ACTIVE' WHERE id=$1",
        )
        .bind(person.employee)
        .bind(hired)
        .execute(&shop.pool)
        .await
        .unwrap();
        if left.is_some() {
            shop.employ(&person, site, hired).await;
        }
        shop.assign(&person, groups[1], since, None).await;

        let listed = shop.listed(&run).await;
        let (status, detail) = shop.pay(&run, &listed, "2026-12").await;
        assert_eq!(status, StatusCode::OK, "{case}: {detail}");
        let missed = days(&hired.to_string(), "2026-12-15");
        assert_eq!(
            shop.asked_days(&run).await,
            [(person.employee, missed)],
            "{case}"
        );
    }
}

/// A run nobody can approve goes back to calculation, by a rejection or at once: the only
/// administrator of a company may not reject what they submitted.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn days_missed_since_the_submission_stop_the_approval(pool: PgPool) {
    let shop = shop(pool).await;
    let decider = shop.decider().await;
    let site = shop.site().await;
    let group = shop.group(site).await;
    let colleague = shop.person(site, LONG_AGO, None).await;
    let december = shop.run(site, group, DECEMBER, THIS_MONTH, 25).await;
    shop.pays(&december, &[colleague.employee], "2026-12").await;

    let approve = || json!({"decision": "APPROVE"});
    let missed = days("2026-12-11", "2026-12-31");
    for rejected in [true, false] {
        let submitted = shop.call("POST", &december, "/submit", None).await;
        assert_eq!(submitted["can_withdraw"], false);
        let late = shop.person(site, LATE, None).await;
        let asked = shop.asked(&december).await;
        let (status, refused) = shop.post(&decider, &december, "decision", approve()).await;
        assert_eq!(status, StatusCode::CONFLICT, "{refused}");
        assert_eq!(refused["error"]["code"], "days_not_listed");
        if rejected {
            let reject = json!({"decision": "REJECT", "reason": "Someone is missing"});
            let (status, read) = shop.post(&decider, &december, "decision", reject).await;
            assert_eq!(status, StatusCode::OK, "{read}");
        }
        let run = shop.call("GET", &december, "", None).await;
        assert_eq!(run["can_withdraw"], true);
        assert_eq!(shop.asked(&december).await, asked);
        shop.call("POST", &december, "/withdraw", None).await;
        shop.call("POST", &december, "/calculate", None).await;
        let asked = shop.asked(&december).await;
        let question = (json!(late.employee), missed.clone(), json!("OPEN"));
        assert!(asked.contains(&question), "{asked:?}");
        shop.decide(&december, json!({"action": "CONFIRM"})).await;
    }
    shop.call("POST", &december, "/submit", None).await;
    let (status, approved) = shop.post(&decider, &december, "decision", approve()).await;
    assert_eq!(status, StatusCode::OK, "{approved}");
    assert_eq!(approved["run"]["status"], "APPROVED");
    let withdrawn: Vec<Option<String>> = sqlx::query_scalar(
        "SELECT after_snap->>'withdrawn_from' FROM audit_events \
         WHERE action='payroll_run.withdraw' AND target_id=$1 ORDER BY created_at",
    )
    .bind(december.id.to_string())
    .fetch_all(&shop.pool)
    .await
    .unwrap();
    assert_eq!(
        withdrawn,
        ["REJECTED", "SUBMITTED"].map(|s| Some(s.to_owned()))
    );
}

/// Once a run is approved, the group's next run asks about the days nobody was asked about.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn days_missed_since_the_approval_are_asked_about_once_on_a_later_run(pool: PgPool) {
    let shop = shop(pool).await;
    let elsewhere = shop.site().await;
    let other_employer = shop.group(elsewhere).await;
    // A membership may not begin in a month whose run is closed, so with another group a late
    // person's begins after days they already worked. What they were in before says nothing of
    // those days: a group they left before they were hired again, or one of another employer.
    for two_groups in [false, true] {
        let site = shop.site().await;
        let group = shop.group(site).await;
        let member = async |person: &Person, group: Uuid, since: Date, until: Option<Date>| {
            if two_groups {
                shop.assign(person, group, since, until).await;
            }
        };
        let other = if two_groups {
            shop.group(site).await
        } else {
            group
        };
        let colleague = shop.person(site, LONG_AGO, None).await;
        member(&colleague, group, LONG_AGO, None).await;
        let december = shop.run(site, group, DECEMBER, THIS_MONTH, 25).await;
        let known = shop.person(site, date!(2026 - 12 - 21), None).await;
        member(&known, group, date!(2026 - 12 - 21), None).await;
        let mut people = vec![colleague.employee];
        shop.pays(&december, &people, "2026-12").await;
        let confirmed = (known.employee, days("2026-12-21", "2026-12-31"));
        assert_eq!(shop.asked_days(&december).await, [confirmed]);
        shop.decide(&december, json!({"action": "CONFIRM"})).await;
        shop.approved(&december).await;

        let late = shop.person(site, LATE, None).await;
        member(&late, other, LONG_AGO, Some(date!(2026 - 06 - 01))).await;
        member(&late, group, JANUARY, None).await;
        let january = shop.run(site, group, JANUARY, THIS_MONTH, 25).await;
        people.extend([known.employee, late.employee]);
        shop.pays(&january, &people, "2027-01").await;
        let missed = (late.employee, days("2026-12-11", "2026-12-31"));
        assert_eq!(shop.asked_days(&january).await, [missed]);
        shop.decide(&january, json!({"action": "CONFIRM"})).await;

        // Later still, both months are missing. January can still ask about its own days, and
        // what was confirmed is not asked about again.
        let later = shop.person(site, LATE, None).await;
        member(&later, other_employer, LATE, Some(FEBRUARY)).await;
        member(&later, group, FEBRUARY, None).await;
        let february = shop.run(site, group, FEBRUARY, THIS_MONTH, 25).await;
        people.push(later.employee);
        shop.pays(&february, &people, "2027-02").await;
        let missed = (later.employee, days("2026-12-11", "2026-12-31"));
        assert_eq!(shop.asked_days(&february).await, [missed]);
        shop.approved(&january).await;
        shop.call("POST", &february, "/calculate", None).await;
        let missed = (later.employee, days("2026-12-11", "2027-01-31"));
        assert_eq!(shop.asked_days(&february).await, [missed]);
        shop.decide(&february, json!({"action": "CONFIRM"})).await;
        shop.approved(&february).await;
        let march = shop
            .run(site, group, date!(2027 - 03 - 01), THIS_MONTH, 25)
            .await;
        shop.pays(&march, &people, "2027-03").await;
        assert_eq!(shop.asked_days(&march).await, []);
    }
}

/// Days left to another group's run are that run's to list or ask about, not this group's again.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn days_left_to_another_group_are_not_asked_about_again(pool: PgPool) {
    let shop = shop(pool).await;
    let site = shop.site().await;
    let (groups, colleagues) = shop.groups(site).await;
    let person = shop.person(site, LONG_AGO, None).await;
    shop.assign(&person, groups[0], LONG_AGO, Some(JANUARY))
        .await;
    shop.assign(&person, groups[1], JANUARY, None).await;
    let january = shop.run(site, groups[1], JANUARY, sixteenth(-1), 25).await;
    shop.pays(&january, &[colleagues[1]], "2027-01").await;
    let asked = &shop.asked_days(&january).await[0].1;
    let first_half = json!([{"from": "2027-01-01", "to": "2027-01-15"}]);
    assert_eq!(asked["unlisted_days"], first_half);
    assert_eq!(asked["awaited_days"][0]["from"], "2026-12-16");
    shop.decide(&january, json!({"action": "CONFIRM"})).await;
    shop.approved(&january).await;
    let february = shop.run(site, groups[1], FEBRUARY, sixteenth(-1), 25).await;
    let both = [colleagues[1], person.employee];
    shop.pays(&february, &both, "2027-02").await;
    assert_eq!(shop.asked_days(&february).await, []);
}

/// Two groups that both leave out someone who moved there and back ask about each day once,
/// until the run that asked is gone.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_day_two_groups_leave_out_is_asked_about_once(pool: PgPool) {
    let shop = shop(pool).await;
    let site = shop.site().await;
    let (groups, colleagues) = shop.groups(site).await;
    let person = shop.person(site, LONG_AGO, None).await;
    let back = date!(2026 - 12 - 16);
    shop.assign(&person, groups[0], LONG_AGO, Some(DECEMBER))
        .await;
    shop.assign(&person, groups[1], DECEMBER, Some(back)).await;
    shop.assign(&person, groups[0], back, None).await;
    let november = date!(2026 - 11 - 01);
    shop.run(site, groups[0], november, THIS_MONTH, 25).await;
    let other = shop.run(site, groups[1], DECEMBER, sixteenth(-1), 25).await;
    let own = shop.run(site, groups[0], DECEMBER, THIS_MONTH, 25).await;
    shop.pays(&other, &[colleagues[1]], "2026-12").await;
    shop.pays(&own, &[colleagues[0]], "2026-12").await;
    let asked = |from, to| [(person.employee, days(from, to))];
    for _ in 0..2 {
        let first_half = asked("2026-12-01", "2026-12-15");
        assert_eq!(shop.asked_days(&other).await, first_half);
        let rest = asked("2026-12-16", "2026-12-31");
        assert_eq!(shop.asked_days(&own).await, rest);
        shop.call("POST", &other, "/calculate", None).await;
        shop.call("POST", &own, "/calculate", None).await;
    }
    // rls-arming: ok owner stands in for the void.
    sqlx::query("UPDATE payroll_draft_runs SET status='VOID' WHERE id=$1")
        .bind(other.id)
        .execute(&shop.pool)
        .await
        .unwrap();
    // Its replacement has not asked yet.
    shop.run(site, groups[1], DECEMBER, sixteenth(-1), 25).await;
    shop.call("POST", &own, "/calculate", None).await;
    let whole = asked("2026-12-01", "2026-12-31");
    assert_eq!(shop.asked_days(&own).await, whole);
}

/// What an employer's run asked about someone says nothing of the employer they are moved to.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_corrected_employer_asks_for_itself(pool: PgPool) {
    let shop = shop(pool).await;
    let sites = [shop.site().await, shop.site().await];
    let person = shop.person(sites[0], LONG_AGO, None).await;
    for site in sites {
        let group = shop.group(site).await;
        let colleague = shop.person(site, LONG_AGO, None).await.employee;
        // rls-arming: ok owner stands in for the corrected employer.
        sqlx::query("UPDATE employment_assignments SET superseded_at=now() WHERE employee_id=$1 AND superseded_at IS NULL")
            .bind(person.employee)
            .execute(&shop.pool)
            .await
            .unwrap();
        let december = shop.run(site, group, DECEMBER, THIS_MONTH, 25).await;
        shop.employ(&person, site, LATE).await;
        shop.pays(&december, &[colleague], "2026-12").await;
        let missed = (person.employee, days("2026-12-11", "2026-12-31"));
        assert_eq!(shop.asked_days(&december).await, [missed]);
    }
}
