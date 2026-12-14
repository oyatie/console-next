//! The crews an applied roster names: previewed, then made and joined as one
//! command. A person already in the crew is left as is, one in another crew
//! is held, a replay answers what the first call did, and a crew at a
//! workplace outside the caller's crew scope is refused with nothing written.
//! Only a file that names a crew asks for the crew grant.

use console_attendance_adapter_postgres::ScheduleStoreError;
use console_attendance_adapter_postgres::schedule::import_crews::join_import_crews;
use console_attendance_application::CallerScope;
use console_hr_adapter_postgres::import::crews::{ImportCrew, ImportCrews};
use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_hr_domain::import::plan::Decisions;
use console_platform_db::with_org_conn;
use sqlx::PgPool;
use uuid::Uuid;

use crate::apply_authorization::directory_holder;
use crate::file_place::set_up;
use crate::harness::{Importer, importer, table};

const SITE: &str = "Synthetic Site";

async fn crew(i: &Importer, site: Uuid, name: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO attendance_crews (id, org_id, workplace_id, name, created_by, idempotency_key, request_fingerprint) VALUES ($1, $2, $3, $4, $5, $6, $7)")
        .bind(id).bind(i.org()).bind(site).bind(name).bind(i.f.principal.user_id.as_uuid())
        .bind(format!("synthetic-crew-{id}")).bind("0".repeat(64))
        .execute(&i.owner).await.unwrap();
    id
}

fn summary(c: &ImportCrew) -> (&str, bool, usize, usize, Vec<(&str, &str)>) {
    let held = c
        .held
        .iter()
        .map(|p| (p.name.as_str(), p.reason.as_str()))
        .collect();
    (c.name.as_str(), c.created, c.joined, c.unchanged, held)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_crews_a_roster_names_are_made_joined_and_held_after_apply(pool: PgPool) {
    let i = importer(pool).await;
    let (site, _) = set_up(&i, SITE).await;
    let sheet = table(
        "Roster",
        0,
        &[
            &["Employee Name", "Hire Date", "Workplace", "Crew"],
            &["Avery Stone", "2024-03-04", SITE, "Day Crew"],
            &["Blair Hart", "2023-01-02", SITE, " day crew "],
            &["Casey Moore", "2022-05-06", SITE, "Night Crew"],
            &["Drew Park", "2021-07-08", SITE, ""],
        ],
    );
    let run = i
        .preview("crews.xlsx", &[sheet], &WorkbookMappingRequest::default())
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, Decisions::default()).await;
    assert_eq!(plan.review.blocking, 0, "{:?}", plan.review.items);
    i.apply(run, &plan.dry_run_digest).await.unwrap();

    // The workplace already has a night crew, and Casey is in another crew.
    let night = crew(&i, site, "night crew").await;
    let other = crew(&i, site, "Other Crew").await;
    let casey = i.person("Casey Moore").await.0;
    sqlx::query("INSERT INTO attendance_crew_members (org_id, crew_id, employee_id, valid_from, created_by) VALUES ($1, $2, $3, DATE '2025-01-01', $4)")
        .bind(i.org()).bind(other).bind(casey).bind(i.f.principal.user_id.as_uuid())
        .execute(&i.owner).await.unwrap();

    let preview =
        i.f.hr
            .import_crews(i.f.principal.clone(), run, None)
            .await
            .unwrap();
    assert!(!preview.applied);
    assert_eq!(
        preview.crews.iter().map(summary).collect::<Vec<_>>(),
        [
            ("Day Crew", true, 2, 0, vec![]),
            (
                "night crew",
                false,
                0,
                0,
                vec![("Casey Moore", "crew_membership_overlap")]
            ),
        ]
    );
    assert_eq!(preview.crews[0].crew_id, None);
    assert_eq!(preview.crews[1].crew_id, Some(night));
    let crews = "SELECT count(*) FROM attendance_crews WHERE org_id = $1";
    let members = "SELECT count(*) FROM attendance_crew_members WHERE org_id = $1";
    assert_eq!(
        (i.count(crews).await, i.count(members).await),
        (2, 1),
        "a preview writes nothing"
    );

    let key = "import-crews-key-0001".to_owned();
    let done =
        i.f.hr
            .import_crews(i.f.principal.clone(), run, Some(key.clone()))
            .await
            .unwrap();
    assert!(done.applied);
    assert_eq!(
        done.crews
            .iter()
            .map(|c| (c.name.as_str(), c.created, c.joined, c.held.len()))
            .collect::<Vec<_>>(),
        [("Day Crew", true, 2, 0), ("night crew", false, 0, 1)]
    );
    assert_eq!((i.count(crews).await, i.count(members).await), (3, 3));
    let day = done.crews[0].crew_id.unwrap();
    let avery = i.person("Avery Stone").await.0;
    let (joined_crew, from): (Uuid, time::Date) = sqlx::query_as(
        "SELECT crew_id, valid_from FROM attendance_crew_members WHERE employee_id = $1",
    )
    .bind(avery)
    .fetch_one(&i.owner)
    .await
    .unwrap();
    assert_eq!(joined_crew, day);
    assert!(
        from > time::macros::date!(2026 - 01 - 01),
        "joined from today, never back-dated"
    );
    let open: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM attendance_crew_members WHERE employee_id = $1 AND valid_to IS NULL",
    )
    .bind(casey)
    .fetch_one(&i.owner)
    .await
    .unwrap();
    assert_eq!(open, 1, "the other crew is never ended");
    let audits: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE org_id = $1 AND action IN ('data_import.crews', 'attendance.crew.create', 'attendance.crew.members')")
        .bind(i.org()).fetch_one(&i.owner).await.unwrap();
    assert_eq!(
        audits, 4,
        "the command, the crew it made and the two who joined"
    );

    let replay: ImportCrews =
        i.f.hr
            .import_crews(i.f.principal.clone(), run, Some(key))
            .await
            .unwrap();
    assert_eq!(replay, done, "a replay answers what the first call did");
    let again =
        i.f.hr
            .import_crews(
                i.f.principal.clone(),
                run,
                Some("import-crews-key-0002".into()),
            )
            .await
            .unwrap();
    assert_eq!(
        again
            .crews
            .iter()
            .map(|c| (
                c.name.as_str(),
                c.created,
                c.joined,
                c.unchanged,
                c.held.len()
            ))
            .collect::<Vec<_>>(),
        [("Day Crew", false, 0, 2, 0), ("night crew", false, 0, 0, 1)]
    );
    assert_eq!(
        (i.count(crews).await, i.count(members).await),
        (3, 3),
        "nothing is duplicated"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_crew_at_a_workplace_outside_the_callers_crew_scope_is_refused(pool: PgPool) {
    let i = importer(pool).await;
    let (site, _) = set_up(&i, SITE).await;
    let sheet = table(
        "Roster",
        0,
        &[
            &["Employee Name", "Hire Date", "Workplace", "Crew"],
            &["Avery Stone", "2024-03-04", SITE, "Day Crew"],
        ],
    );
    i.load("scope.xlsx", &[sheet], Decisions::default()).await;
    let avery = i.person("Avery Stone").await.0;
    let other_branch = CallerScope {
        org_id: i.org(),
        user_id: *i.f.principal.user_id.as_uuid(),
        branch_ids: vec![Uuid::new_v4()],
        org_wide: false,
    };
    let refused = with_org_conn::<_, _, ScheduleStoreError>(&i.f.rt, i.f.principal.org_id, |tx| {
        Box::pin(async move {
            join_import_crews(
                tx,
                &other_branch,
                "seed",
                &[(avery, "Day Crew".into())],
                true,
            )
            .await
            .map(|_| ())
        })
    })
    .await;
    assert!(
        matches!(refused, Err(ScheduleStoreError::Forbidden)),
        "{refused:?}"
    );
    assert_eq!(
        i.count("SELECT count(*) FROM attendance_crews WHERE org_id = $1")
            .await,
        0
    );
    let _ = site;
}

async fn applied(i: &Importer, file: &str, rows: &[&[&str]]) -> Uuid {
    let run = i
        .preview(
            file,
            &[table("Roster", 0, rows)],
            &WorkbookMappingRequest::default(),
        )
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, Decisions::default()).await;
    assert_eq!(plan.review.blocking, 0, "{:?}", plan.review.items);
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    run
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_importer_without_the_crew_grant_is_asked_for_it_only_when_the_file_names_a_crew(
    pool: PgPool,
) {
    let mut i = importer(pool).await;
    set_up(&i, SITE).await;
    let plain = applied(
        &i,
        "plain.xlsx",
        &[
            &["Employee Name", "Hire Date", "Workplace"],
            &["Avery Stone", "2024-03-04", SITE],
        ],
    )
    .await;
    let named = applied(
        &i,
        "named.xlsx",
        &[
            &["Employee Name", "Hire Date", "Workplace", "Crew"],
            &["Blair Hart", "2023-01-02", SITE, "Day Crew"],
        ],
    )
    .await;
    directory_holder(&mut i).await;

    let none =
        i.f.hr
            .import_crews(i.f.principal.clone(), plain, None)
            .await
            .unwrap();
    assert!(none.crews.is_empty() && none.held.is_empty(), "{none:?}");
    let refused =
        i.f.hr
            .import_crews(i.f.principal.clone(), named, None)
            .await
            .unwrap_err();
    assert_eq!(refused.status, http::StatusCode::FORBIDDEN, "{refused:?}");
    let refused =
        i.f.hr
            .import_crews(
                i.f.principal.clone(),
                named,
                Some("import-crews-key-0003".into()),
            )
            .await
            .unwrap_err();
    assert_eq!(refused.status, http::StatusCode::FORBIDDEN, "{refused:?}");
    assert_eq!(
        i.count("SELECT count(*) FROM attendance_crews WHERE org_id = $1")
            .await,
        0,
        "a refusal writes nothing"
    );
}
