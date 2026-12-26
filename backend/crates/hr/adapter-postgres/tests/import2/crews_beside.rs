// SPDX-License-Identifier: LicenseRef-Proprietary
//! What goes on beside a roster that assigns crews: a month is closed, somebody makes the crew by
//! hand, another roster names it too.

use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_hr_domain::import::plan::Decisions;
use console_platform_db::{
    PeriodLockDomain, await_period_lock_key, lock_close_key, lock_period_lock_key,
};
use console_platform_test_support::overlap::overlap;
use sqlx::PgPool;
use uuid::Uuid;

use crate::crews::{SITE, crew, summary};
use crate::file_place::set_up;
use crate::harness::{Importer, importer, table};

/// A crew brings its schedule along from the day somebody joins it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn nobody_joins_a_crew_in_a_closed_month(pool: PgPool) {
    let i = importer(pool).await;
    let (site, _) = set_up(&i, SITE).await;
    let run = day_crew(&i, &["Avery Stone", "Blair Hart"]).await;
    let day = crew(&i.owner, &i, site, "Day Crew").await;
    let blair = i.person("Blair Hart").await.0;
    sqlx::query("INSERT INTO attendance_crew_members (org_id, crew_id, employee_id, valid_from, created_by) VALUES ($1, $2, $3, DATE '2025-01-01', $4)")
        .bind(i.org()).bind(day).bind(blair).bind(i.f.principal.user_id.as_uuid())
        .execute(&i.owner).await.unwrap();

    let mut close = i.owner.begin().await.unwrap();
    lock_close_key(&mut close, i.org()).await.unwrap();
    sqlx::query(
        "INSERT INTO attendance_month_closes (org_id, month, branch_id, checks, attested_by) \
         SELECT org_id, date_trunc('month', now() AT TIME ZONE 'Asia/Seoul')::date, default_branch_id, '{}', $2 FROM workplaces WHERE id = $1",
    )
    .bind(site)
    .bind(i.f.principal.user_id.as_uuid())
    .execute(close.as_mut())
    .await
    .unwrap();
    let ask = |key: Option<&str>| {
        i.f.hr
            .import_crews(i.f.principal.clone(), run, key.map(str::to_owned))
    };
    let beside = overlap(&i.owner, close, ask(Some("import-crews-key-0001")), async {
    })
    .await;
    assert!(beside.overlapped, "the close was still judging its days");
    let preview = ask(None).await;
    for answer in [beside.first, preview] {
        assert_eq!(
            answer
                .unwrap()
                .crews
                .iter()
                .map(summary)
                .collect::<Vec<_>>(),
            [(
                "Day Crew",
                false,
                0,
                1,
                vec![("Avery Stone", "schedule_month_closed")]
            )]
        );
    }
    let members = "SELECT count(*) FROM attendance_crew_members WHERE org_id = $1";
    assert_eq!(i.count(members).await, 1);
}

/// An applied roster that puts these people in the day crew.
async fn day_crew(i: &Importer, names: &[&str]) -> Uuid {
    let mut rows = vec![vec!["Employee Name", "Hire Date", "Workplace", "Crew"]];
    rows.extend(
        names
            .iter()
            .map(|name| vec![*name, "2024-03-04", SITE, "Day Crew"]),
    );
    let rows: Vec<&[&str]> = rows.iter().map(Vec::as_slice).collect();
    let sheet = table("Roster", 0, &rows);
    let run = i
        .preview("crew.xlsx", &[sheet], &WorkbookMappingRequest::default())
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, Decisions::default()).await;
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    run
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_crew_somebody_makes_meanwhile_is_joined(pool: PgPool) {
    let i = importer(pool).await;
    let (site, _) = set_up(&i, SITE).await;
    let run = day_crew(&i, &["Avery Stone"]).await;
    let mut making = i.owner.begin().await.unwrap();
    let made = crew(making.as_mut(), &i, site, "day crew").await;
    let key = Some("import-crews-race-0001".to_owned());
    let command = i.f.hr.import_crews(i.f.principal.clone(), run, key);
    // Somebody clocks in, then somebody locks the month again by hand.
    let others = async {
        let mut tx = i.owner.begin().await.unwrap();
        await_period_lock_key(&mut tx, PeriodLockDomain::Payroll, i.org())
            .await
            .unwrap();
        let crews = "SELECT count(*) FROM attendance_crews WHERE org_id = $1";
        let clocked_in_meanwhile = i.count(crews).await == 0;
        lock_period_lock_key(&mut tx, PeriodLockDomain::Payroll, i.org())
            .await
            .unwrap();
        clocked_in_meanwhile
    };
    let beside = overlap(&i.owner, making, command, others).await;
    assert!(beside.overlapped, "the crew was there before the command");
    assert!(beside.second, "a clock-in waited for the whole import");
    assert!(!beside.meanwhile, "the month was locked beside the import");
    let done = beside.first.unwrap();
    assert_eq!(summary(&done.crews[0]), ("day crew", false, 1, 0, vec![]));
    assert_eq!(done.crews[0].crew_id, Some(made));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn two_runs_making_the_same_crew_at_once_both_join_it(pool: PgPool) {
    let i = importer(pool).await;
    set_up(&i, SITE).await;
    let runs = [
        day_crew(&i, &["Avery Stone"]).await,
        day_crew(&i, &["Blair Hart"]).await,
    ];
    // One waits to make the crew, the other for the first.
    let mut gate = i.owner.begin().await.unwrap();
    sqlx::query("LOCK TABLE attendance_crews IN SHARE MODE")
        .execute(gate.as_mut())
        .await
        .unwrap();
    let command = |run: Uuid, key: &str| {
        i.f.hr
            .import_crews(i.f.principal.clone(), run, Some(key.to_owned()))
    };
    let beside = overlap(
        &i.owner,
        gate,
        command(runs[0], "import-crews-race-0001"),
        command(runs[1], "import-crews-race-0002"),
    )
    .await;
    assert!(beside.overlapped && !beside.meanwhile);
    let (first, second) = (beside.first, beside.second);
    let (first, second) = (first.unwrap(), second.unwrap());
    let made = [&first, &second].map(|done| {
        let crew = &done.crews[0];
        (crew.created, crew.joined, crew.crew_id.unwrap())
    });
    assert_eq!(
        made.map(|(created, ..)| created)
            .iter()
            .filter(|c| **c)
            .count(),
        1,
        "one makes the crew, the other joins it: {made:?}"
    );
    assert_eq!(made[0].2, made[1].2);
    assert_eq!(made.map(|(_, joined, _)| joined), [1, 1]);
    assert_eq!(
        (
            i.count("SELECT count(*) FROM attendance_crews WHERE org_id = $1")
                .await,
            i.count("SELECT count(*) FROM attendance_crew_members WHERE org_id = $1")
                .await
        ),
        (1, 2)
    );
}
