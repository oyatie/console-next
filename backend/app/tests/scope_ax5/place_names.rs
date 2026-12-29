// SPDX-License-Identifier: LicenseRef-Proprietary
//! The names a person's record carries (employer and workplace on the placements, the department path
//! on the profile) are the ones the reader's own lists show: a reader of people whose org grant ends
//! elsewhere, or who holds none, learns no name this way.
use super::org_units::{org_reader_lines, units};
use super::*;

fn by_id(items: &Value, id: &str) -> Value {
    let found = items
        .as_array()
        .and_then(|a| a.iter().find(|x| x["id"] == id));
    found.cloned().unwrap_or_default()
}

async fn record(ctx: &Ctx, person: &str) -> (Value, StatusCode, Value) {
    let (status, detail) = ctx
        .call("GET", &format!("/api/v1/employees/{person}"), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let uri = format!("/api/v1/employment-assignments?employee_id={person}");
    let (status, placed) = ctx.call("GET", &uri, None).await;
    (detail, status, placed)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_record_names_its_places_as_the_readers_own_lists_do(pool: PgPool) {
    let mut w = world::world_with_lines(pool, org_reader_lines()).await;
    // A second department under the first, where person a1 sits.
    let mut tx = w.pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO org_unit_revisions (org_id,org_unit_id,version,command_id,actor_id,payload_digest,attributes,receipt) \
         SELECT org_id, org_unit_id, version + 1, gen_random_uuid(), actor_id, payload_digest, \
                jsonb_set(attributes, '{parent_id}', to_jsonb($2::text)), receipt \
         FROM org_unit_revisions WHERE org_unit_id = $1::uuid ORDER BY version DESC LIMIT 1",
    )
    .bind(&w.dept_x)
    .bind(&w.dept_y)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let (le_a, wp_a, a1) = (w.le_a.clone(), w.wp_a.clone(), w.a1.clone());
    let at_entity = w.holder("LEGAL_ENTITY", Some(&le_a)).await;
    let at_workplace = w.holder("WORKPLACE", Some(&wp_a)).await;
    let (_, all) = units(&w.ops).await;
    let name = |id: &str| all.iter().find(|u| u["id"] == id).unwrap()["name"].clone();
    let path = json!([name(&w.dept_y), name(&w.dept_x)]);
    for (who, reader) in [
        ("ops", &w.ops),
        ("legal entity", &at_entity),
        ("workplace", &at_workplace),
    ] {
        let (_, list) = reader.call("GET", "/api/v1/legal-entities", None).await;
        let entity = by_id(&list["items"], &le_a);
        let workplace = by_id(&entity["workplaces"], &wp_a);
        assert!(workplace["current"]["name"].is_string(), "{who}: {list}");
        let (detail, status, placed) = record(reader, &a1).await;
        assert_eq!(detail["org_unit_path"], path, "{who}: {detail}");
        assert_eq!(status, StatusCode::OK, "{who}: {placed}");
        let now = &placed["items"][0];
        assert_eq!(now["workplace_name"], workplace["current"]["name"], "{who}");
        for key in ["name", "display_name", "english_name"] {
            let served = &now["legal_entity_names"][key];
            assert_eq!(served, &entity["current"][key], "{who} {key}: {placed}");
        }
    }
}

// A person at the sibling plant who came from the head office and still sits on one of its
// departments: the plant's reader sees the person, not the head office.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_place_outside_the_readers_lists_stays_unnamed_on_a_record_it_reads(pool: PgPool) {
    let mut w = world::world_with_lines(pool, org_reader_lines()).await;
    let (plant, _, person) = w.sibling().await;
    let mut tx = w.pool.begin().await.unwrap();
    for sql in [
        "SET LOCAL session_replication_role = replica",
        "UPDATE employees SET org_unit_id = $2::uuid WHERE id = $1::uuid AND $3::text <> ''",
        "INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, valid_from, valid_to, cause, command_id, actor_id) \
         SELECT org_id, employee_id, legal_entity_id, $3::uuid, valid_from - 30, valid_from - 1, 'SETUP_BIND', gen_random_uuid(), actor_id \
         FROM employment_assignments WHERE employee_id = $1::uuid AND superseded_at IS NULL AND $2::text <> ''",
    ] {
        let mut query = sqlx::query(sql);
        if sql.contains("$1") {
            query = query.bind(&person).bind(&w.dept_x).bind(&w.wp_a);
        }
        query.execute(&mut *tx).await.unwrap();
    }
    tx.commit().await.unwrap();

    let reader = w.holder("WORKPLACE", Some(&plant)).await;
    let (detail, status, placed) = record(&reader, &person).await;
    assert_eq!(detail["org_unit_path"], json!([]), "{detail}");
    assert_eq!(status, StatusCode::OK, "{placed}");
    assert_eq!(placed["items"][0]["workplace_name"], "Sibling plant");

    // The ops account reads both, so what the plant's reader misses was withheld.
    let (detail, _, all) = record(&w.ops, &person).await;
    assert_eq!(detail["org_unit_path"].as_array().unwrap().len(), 1);
    let head_office = all["items"][1]["workplace_name"].as_str().unwrap();
    assert!(!placed.to_string().contains(head_office), "{placed}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_reader_of_people_whose_unit_and_entity_lists_are_refused_learns_no_name(pool: PgPool) {
    let mut w = world::world_with_lines(pool, org_reader_lines()).await;
    let people = json!([{ "domain": "hr_basic", "levels": ["edit"] }]);
    let people = w.role("People reader", people).await;
    let user = support::add_user(&w.pool, w.org, &[]).await;
    w.grant(user, &people, "TENANT", None).await;
    let reader = support::ctx(&w.pool, w.org, user, &[], None).await;
    for list in ["/api/v1/org-units", "/api/v1/legal-entities"] {
        let (status, refusal) = reader.call("GET", list, None).await;
        assert_eq!(status, FORBIDDEN, "{list}: {refusal}");
    }
    let (detail, status, placed) = record(&reader, &w.a1).await;
    assert!(detail.get("org_unit_path").is_none(), "{detail}");
    assert_eq!(status, FORBIDDEN, "{placed}");
}
