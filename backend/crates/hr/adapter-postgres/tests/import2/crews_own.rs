// SPDX-License-Identifier: LicenseRef-Proprietary
//! Nobody puts themselves in a crew through a roster.

use console_hr_adapter_postgres::import::crews::ImportCrews;
use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_hr_domain::import::plan::Decisions;
use sqlx::PgPool;
use uuid::Uuid;

use crate::crews::{SITE, summary};
use crate::file_place::set_up;
use crate::harness::{Importer, importer, table};
use crate::own_row::link;

/// The roster of two people at `SITE` with this position, planned and applied.
async fn titled(i: &Importer, position: &str) -> Uuid {
    let line = |number, name| [number, name, "2024-03-04", SITE, "Day Crew", position];
    let sheet = table(
        "Roster",
        0,
        &[
            &[
                "employee_number",
                "name",
                "hire_date",
                "Workplace",
                "Crew",
                "position",
            ],
            &line("O-1", "Sole Admin"),
            &line("O-2", "Other Person"),
        ],
    );
    let mapping = WorkbookMappingRequest::default();
    let run = i.preview("titled.xlsx", &[sheet], &mapping).await;
    let run = run.unwrap().run_id;
    let plan = i.dry_run(run, Decisions::default()).await;
    assert_eq!(plan.review.blocking, 0, "{:?}", plan.review.items);
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    run
}

async fn join(i: &Importer, run: Uuid, key: Option<&str>) -> ImportCrews {
    let key = key.map(str::to_owned);
    i.f.hr
        .import_crews(i.f.principal.clone(), run, key)
        .await
        .unwrap()
}

/// The own line joins no crew through the import: it is named, and nobody else waits for it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn nobody_puts_themselves_in_a_crew_through_a_roster(pool: PgPool) {
    let mut i = importer(pool).await;
    let (site, _) = set_up(&i, SITE).await;
    let sheet = table(
        "Roster",
        0,
        &[
            &["Employee Name", "Hire Date", "Workplace", "Crew"],
            &["Avery Stone", "2024-03-04", SITE, "Day Crew"],
            &["Blair Hart", "2023-01-02", SITE, "Day Crew"],
        ],
    );
    let run = i
        .preview("crews.xlsx", &[sheet], &WorkbookMappingRequest::default())
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, Decisions::default()).await;
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    let own = i.person("Avery Stone").await.0;
    link(&i, own).await;
    for key in [None, Some("import-crews-key-0003")] {
        let done = join(&i, run, key).await;
        assert_eq!(
            done.crews.iter().map(summary).collect::<Vec<_>>(),
            [("Day Crew", true, 1, 0, vec![])]
        );
        let held: Vec<_> = done
            .held
            .iter()
            .map(|p| (p.name.as_str(), p.reason.as_str()))
            .collect();
        assert_eq!(held, [("Avery Stone", "own_record")]);
    }
    let members = "SELECT count(*) FROM attendance_crew_members WHERE org_id = $1";
    assert_eq!(i.count(members).await, 1);

    // Whoever presses then: the line is still that of the person who brought the file.
    i.f.principal.user_id = console_platform_test_support::seed_active_user(
        &i.owner,
        i.org(),
        "SUPER_ADMIN",
        "Colleague",
    )
    .await;
    let seen = join(&i, run, None).await;
    assert_eq!(
        (seen.held.len(), seen.held[0].reason.as_str()),
        (1, "makers_record")
    );

    // Somebody else put them there: nothing is left to do, so nothing is named.
    sqlx::query("INSERT INTO attendance_crew_members (org_id, crew_id, employee_id, valid_from, created_by) \
                 SELECT $1, id, $2, DATE '2025-01-01', $3 FROM attendance_crews WHERE org_id = $1 AND workplace_id = $4")
        .bind(i.org()).bind(own).bind(i.f.principal.user_id.as_uuid()).bind(site)
        .execute(&i.owner).await.unwrap();
    let done = join(&i, run, None).await;
    assert_eq!(
        done.crews.iter().map(summary).collect::<Vec<_>>(),
        [("Day Crew", false, 0, 2, vec![])]
    );
    assert_eq!(done.held, []);
}

/// Their position, their home workplace and their crew come from one file: one line to review.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_sole_administrator_is_flagged_once_for_one_import(pool: PgPool) {
    let mut i = importer(pool).await;
    set_up(&i, SITE).await;
    titled(&i, "Assistant").await;
    let own = i.person("Sole Admin").await.0;
    link(&i, own).await;
    // Somebody from before the workplaces were routed: their home is still to fill.
    let mut tx = i.owner.begin().await.unwrap();
    let unrouted = sqlx::AssertSqlSafe(format!(
        "SET LOCAL session_replication_role = replica; \
         UPDATE employees SET home_branch_id = NULL WHERE id = '{own}'"
    ));
    sqlx::raw_sql(unrouted).execute(tx.as_mut()).await.unwrap();
    tx.commit().await.unwrap();
    sqlx::query("UPDATE users SET is_tenant_ops = true WHERE org_id = $1 AND id = $2")
        .bind(i.org())
        .bind(i.f.principal.user_id.as_uuid())
        .execute(&i.owner)
        .await
        .unwrap();
    i.f.principal = i.f.principal.clone().with_tenant_ops(true);

    let facts = "SELECT position, home_branch_id IS NOT NULL, (SELECT count(*) FROM attendance_crew_members m \
                   WHERE m.org_id = e.org_id AND m.employee_id = e.id) FROM employees e WHERE id = $1";
    let facts = async || -> (Option<String>, bool, i64) {
        let read = sqlx::query_as(facts).bind(own);
        read.fetch_one(&i.owner).await.unwrap()
    };
    assert_eq!(facts().await, (Some("Assistant".into()), false, 0));
    let flagged = "SELECT count(*) FROM audit_events WHERE org_id = $1 \
                   AND action = 'authz.own_record.break_glass'";
    for (position, key, times) in [
        ("Manager", "import-crews-key-0004", 1),
        ("Director", "import-crews-key-0005", 2),
    ] {
        let run = titled(&i, position).await;
        join(&i, run, Some(key)).await;
        assert_eq!(facts().await, (Some(position.into()), true, 1));
        assert_eq!(
            i.count(flagged).await,
            times,
            "one line to review for each file"
        );
    }
}
