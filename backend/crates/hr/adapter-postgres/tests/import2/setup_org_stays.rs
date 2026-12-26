// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a setup run created and its rollback leaves, because people it does not take are placed
//! there: the preview says what stays and who holds it, and the rollback does as it said.
//! People and companies are synthetic.

use console_hr_adapter_postgres::lifecycle::requests::CreateEmployeeLifecycleEventRequest;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::harness::{Importer, importer};
use crate::second_upload_undo_place::previewed;
use crate::setup_org::{
    ENTITIES, FIRST, SECOND, SITE, TEAM, WORKPLACES, count, dry, roll_back, roster,
};

async fn applied(i: &Importer, file: &str, rows: &[Vec<String>]) -> Uuid {
    let (run, plan) = dry(i, file, rows).await;
    assert_eq!(plan.review.blocking, 0, "{:?}", plan.review.items);
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    run
}

/// `[legal entities, workplaces, departments]` that go, and `[kind, records, people, names]` of
/// what stays.
async fn said(i: &Importer, run: Uuid) -> [Value; 2] {
    let preview = previewed(i, run).await;
    let names = |list: &Value| -> Vec<Value> {
        (list.as_array().into_iter().flatten())
            .map(|record| record["name"].clone())
            .collect()
    };
    let goes = ["legal_entities", "workplaces", "departments"]
        .map(|kind| json!(names(&preview["removes"][kind])));
    let stays = (preview["stays"].as_array().into_iter().flatten())
        .map(|s| json!([s["kind"], names(&s["records"]), s["people"], s["held_by"]]))
        .collect();
    [json!(goes), Value::Array(stays)]
}

/// Legal entities, workplaces and departments named [`TEAM`] that stand.
async fn standing(i: &Importer) -> [i64; 3] {
    let teams = "SELECT count(*) FROM org_units u WHERE u.org_id = $1 AND (SELECT \
        r.attributes->>'name' = 'Sales 1' AND r.attributes->>'status' = 'active' \
        FROM org_unit_revisions r WHERE r.org_unit_id = u.id ORDER BY r.version DESC LIMIT 1)";
    [
        count(i, ENTITIES).await,
        count(i, WORKPLACES).await,
        count(i, teams).await,
    ]
}

/// The file gave one person the workplace alone; somebody put them into its new department since.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_somebody_was_put_into_by_hand_stays_and_says_who_holds_it(pool: PgPool) {
    let i = importer(pool).await;
    let mut places = roster(1)[..3].to_vec();
    let mut people = places.clone();
    for row in &mut people[1..] {
        row[4..7].fill(String::new());
    }
    applied(&i, "people.xlsx", &people).await;
    places[1][6] = String::new();
    let run = applied(&i, "places.xlsx", &places).await;
    let all = [json!([[FIRST], [SITE], [TEAM]]), json!([])];
    assert_eq!(said(&i, run).await, all);

    let [one, two] = [
        i.person(&places[1][0]).await.0,
        i.person(&places[2][0]).await.0,
    ];
    let team: Uuid = sqlx::query_scalar("SELECT org_unit_id FROM employees WHERE id = $1")
        .bind(two)
        .fetch_one(&i.owner)
        .await
        .unwrap();
    let yesterday = time::OffsetDateTime::now_utc().date() - time::Duration::days(1);
    let body: CreateEmployeeLifecycleEventRequest = serde_json::from_value(json!({
        "event_type": "TRANSFER", "effective_date": yesterday.to_string(),
        "to_org_unit_id": team, "to_org_unit": TEAM, "comment": "synthetic",
    }))
    .unwrap();
    let key = Uuid::new_v4().to_string();
    (i.f.hr
        .record_lifecycle_event(i.f.principal.clone(), one, key, body))
    .await
    .unwrap();
    let held = |kind, name| json!([kind, [name], 1, [places[1][0]]]);
    let stays = json!([
        held("legal_entity", FIRST),
        held("workplace", SITE),
        held("department", TEAM),
    ]);
    assert_eq!(said(&i, run).await, [json!([[], [], []]), stays]);
    roll_back(&i, run).await;
    assert_eq!(standing(&i).await, [1, 1, 1]);
}

/// A later file put people into the second company alone: the first goes, its department with it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn only_the_company_a_later_file_used_stays(pool: PgPool) {
    let i = importer(pool).await;
    let run = applied(&i, "two-entities.xlsx", &roster(1)).await;
    let mut later = roster(11);
    later.drain(1..3);
    applied(&i, "second-only.xlsx", &later).await;
    let both = json!([later[1][0], later[2][0]]);
    let stays = json!([
        ["legal_entity", [SECOND], 2, both],
        ["workplace", [SITE], 2, both],
        ["department", [TEAM], 1, [later[1][0]]],
    ]);
    let goes = json!([[FIRST], [SITE], [TEAM]]);
    assert_eq!(said(&i, run).await, [goes, stays]);
    roll_back(&i, run).await;
    assert_eq!(standing(&i).await, [1, 1, 1]);
}

/// A department added by hand under the one a file created: that one stays, with nobody in it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_with_one_added_under_it_stays(pool: PgPool) {
    let i = importer(pool).await;
    let mut office = roster(1)[..2].to_vec();
    office[1][6] = String::new();
    applied(&i, "office.xlsx", &office).await;
    let team_of_two = roster(11)[..3].to_vec();
    let run = applied(&i, "team.xlsx", &team_of_two).await;
    assert_eq!(said(&i, run).await, [json!([[], [], [TEAM]]), json!([])]);
    let under = i.unit("Added team").await;
    sqlx::query(
        "INSERT INTO org_unit_revisions (org_id, org_unit_id, version, command_id, actor_id, \
           payload_digest, attributes, receipt) \
         SELECT r.org_id, r.org_unit_id, 2, gen_random_uuid(), r.actor_id, r.payload_digest, \
           r.attributes || jsonb_build_object('parent_id', e.org_unit_id::text), r.receipt \
         FROM org_unit_revisions r, employees e WHERE r.org_unit_id = $1 AND e.id = $2",
    )
    .bind(under)
    .bind(i.person(&team_of_two[1][0]).await.0)
    .execute(&i.owner)
    .await
    .unwrap();
    let stays = json!([["department", [TEAM], 0, []]]);
    assert_eq!(said(&i, run).await, [json!([[], [], []]), stays]);
    roll_back(&i, run).await;
    assert_eq!(standing(&i).await, [1, 1, 1]);
}
