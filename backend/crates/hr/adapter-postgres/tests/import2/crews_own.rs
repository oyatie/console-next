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
