// SPDX-License-Identifier: LicenseRef-Proprietary
//! An import after go-live: whoever's first day is on or after the go-live day gets the hiring
//! event, tasks and filings that a registration by hand gives; whoever started before it does not.

use console_hr_adapter_postgres::clock::today_kst;
use console_hr_adapter_postgres::directory::create::register_in_tx;
use console_hr_adapter_postgres::directory::normalize::normalize_create_employee_request;
use serde_json::{Value, json};
use sqlx::PgPool;
use time::Duration;
use uuid::Uuid;

use crate::harness::{Importer, importer};
use crate::shared::{HQ_ROW, setup_headquarters, stage_roster};

const GO_LIVE: i32 = 10;

pub(crate) fn day(days: i64) -> String {
    (today_kst() + Duration::days(days)).to_string()
}

/// The tenant went live [`GO_LIVE`] days ago.
pub(crate) async fn live(i: &Importer) {
    sqlx::query(
        "UPDATE tenant_phase SET phase = 'OPERATING', go_live_at = now() - make_interval(days => $2), \
           go_live_by = $3, go_live_preview_digest = repeat('a', 64) WHERE org_id = $1",
    )
    .bind(i.org())
    .bind(GO_LIVE)
    .bind(*i.f.principal.user_id.as_uuid())
    .execute(&i.owner)
    .await
    .unwrap();
}

/// Stages a sheet of one person for each first day, at the headquarters.
pub(crate) async fn staged(i: &Importer, sheet: &str, days: &[i64]) -> (Uuid, String) {
    let [_, name, _, kind, workplace, _, position] = HQ_ROW;
    let people: Vec<[String; 3]> = (days.iter().enumerate())
        .map(|(n, d)| {
            let number = format!("{sheet}-{n:04}");
            [number, format!("{name}{sheet}{n:04}"), day(*d)]
        })
        .collect();
    let rows: Vec<[&str; 7]> = (people.iter())
        .map(|[number, name, hire]| [number, name, hire, kind, workplace, "", position])
        .collect();
    let rows: Vec<&[&str]> = rows.iter().map(<[&str; 7]>::as_slice).collect();
    stage_roster(i, sheet, &rows).await
}

/// Applies what [`staged`] prepares: the run and its people, in the order of `days`.
pub(crate) async fn started(i: &Importer, sheet: &str, days: &[i64]) -> (Uuid, Vec<Uuid>) {
    let (run, digest) = staged(i, sheet, days).await;
    let report = i.apply(run, &digest).await.unwrap();
    assert_eq!(report.inserted, days.len());
    let ids = sqlx::query_scalar(
        "SELECT id FROM employees WHERE org_id = $1 AND employee_number LIKE $2 || '-%' \
         ORDER BY employee_number",
    )
    .bind(i.org())
    .bind(sheet)
    .fetch_all(&i.owner)
    .await
    .unwrap();
    (run, ids)
}

/// Everything a person's start opened: events, cases, tasks and the filings behind them.
pub(crate) async fn opened(i: &Importer, employee: Uuid) -> Value {
    sqlx::query_scalar(
        "SELECT jsonb_build_object( \
           'events', (SELECT jsonb_agg(jsonb_build_object('type', event_type, 'state', state, \
              'from', from_status, 'to', to_status, 'company', to_company, 'unit', to_org_unit_id, \
              'position', to_position, 'on', effective_date, 'code', comment_code)) \
              FROM employee_lifecycle_events WHERE employee_id = $1), \
           'cases', (SELECT jsonb_agg(jsonb_build_object('kind', kind, 'state', state, \
              'entity', legal_entity_id, 'workplace', workplace_id, 'branch', branch_id, \
              'employed', employment_id IS NOT NULL, 'on', effective_date)) \
              FROM lifecycle_cases WHERE employee_id = $1), \
           'tasks', (SELECT jsonb_agg(jsonb_build_object('key', t.item_key, 'status', t.status, \
              'why', t.status_code, 'due', t.due_date, 'filed', t.filing_obligation_id IS NOT NULL) \
              ORDER BY t.item_key) FROM lifecycle_case_items t JOIN lifecycle_cases c ON c.id = t.case_id \
              WHERE c.employee_id = $1), \
           'filings', (SELECT jsonb_agg(o.filing_kind || ' ' || o.insurer ORDER BY o.insurer) \
              FROM filing_obligations o JOIN employee_lifecycle_events l ON l.id = o.event_id \
              WHERE l.employee_id = $1))",
    )
    .bind(employee)
    .fetch_one(&i.owner)
    .await
    .unwrap()
}

/// The registration by hand of somebody with the facts of `like`, placed at `at`.
async fn by_hand(i: &Importer, like: Uuid, (entity, workplace): (Uuid, Uuid)) -> Uuid {
    let (company, hire, birth): (String, String, String) =
        sqlx::query_as("SELECT company, hire_date, birth_date::TEXT FROM employees WHERE id = $1")
            .bind(like)
            .fetch_one(&i.owner)
            .await
            .unwrap();
    let mut body = i.f.body("by-hand", "REGULAR");
    body.company = company;
    body.org_unit_id = None;
    body.hire_date = Some(hire);
    body.birth_date = Some(birth);
    body.id_type = Some("RRN".into());
    body.legal_entity_id = Some(entity);
    body.workplace_id = Some(workplace);
    let request = normalize_create_employee_request(body).unwrap();
    let mut tx = i.f.rt.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(i.org().to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    let (detail, ..) = register_in_tx(&mut tx, &i.f.principal, &request, Uuid::new_v4())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    detail.employee.id
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn whoever_starts_from_go_live_on_gets_what_a_registration_by_hand_gives(pool: PgPool) {
    let i = importer(pool).await;
    let at = setup_headquarters(&i, i.f.branch).await;
    live(&i).await;
    let go_live = -i64::from(GO_LIVE);
    let (_, people) = started(&i, "LIVE", &[0, -3, go_live, go_live - 1, 5]).await;
    for (person, state) in [
        (0, "APPLIED"),
        (1, "APPLIED"),
        (2, "APPLIED"),
        (4, "SCHEDULED"),
    ] {
        let imported = opened(&i, people[person]).await;
        assert_eq!(imported["events"][0]["state"], state, "{imported}");
        assert_eq!(imported["events"][0]["type"], "ONBOARD", "{imported}");
        assert_eq!(imported["cases"][0]["workplace"], json!(at.1), "{imported}");
        assert_eq!(
            imported["filings"].as_array().map(Vec::len),
            Some(4),
            "{imported}"
        );
    }
    assert_eq!(
        opened(&i, people[1]).await,
        opened(&i, by_hand(&i, people[1], at).await).await
    );
    let before = opened(&i, people[3]).await;
    let none = json!({"events": null, "cases": null, "tasks": null, "filings": null});
    assert_eq!(before, none, "started before go-live");
    // Everybody who works here already has an employment, the event or not.
    assert_eq!(
        i.count(
            "SELECT count(*) FROM import_run_effects WHERE org_id = $1 AND effect = 'employment_opened'"
        )
        .await,
        4
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_tenant_in_setup_imports_whoever_started_as_already_employed(pool: PgPool) {
    let i = importer(pool).await;
    setup_headquarters(&i, i.f.branch).await;
    let (_, people) = started(&i, "SETUP", &[0, -3]).await;
    let none = json!({"events": null, "cases": null, "tasks": null, "filings": null});
    for person in people {
        assert_eq!(opened(&i, person).await, none);
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_same_people_imported_again_start_once(pool: PgPool) {
    let i = importer(pool).await;
    setup_headquarters(&i, i.f.branch).await;
    live(&i).await;
    let (run, people) = started(&i, "TWICE", &[-1, 5]).await;
    let first = [opened(&i, people[0]).await, opened(&i, people[1]).await];
    assert_eq!(first[0]["events"][0]["state"], "APPLIED", "{}", first[0]);
    let (second, digest) = staged(&i, "TWICE", &[-1, 5]).await;
    assert_ne!(second, run);
    assert_eq!(i.apply(second, &digest).await.unwrap().inserted, 0);
    let after = [opened(&i, people[0]).await, opened(&i, people[1]).await];
    assert_eq!(after, first);
}
