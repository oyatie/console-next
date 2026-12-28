// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whoever may change a workplace is shown its representative, mobile number and e-mail in every
//! read a form is filled from, so an edit of its name keeps them. The same reader is not shown a
//! neighbouring workplace's, and whoever may only read is shown none.
use super::*;

const FIELDS: [&str; 3] = ["representative_name", "mobile", "email"];

/// What each of the three workplaces holds: the text a read shows of it.
fn held(n: usize) -> [String; 3] {
    [
        format!("Representative {n}"),
        format!("010-1234-000{n}"),
        format!("place{n}@example.com"),
    ]
}

/// The whole state a form sends for the workplace a read gave it.
fn form(read: &Value) -> Value {
    let now = &read["current"];
    json!({
        "expected_version": now["version"], "effective_from": support::today_kst(),
        "reason_code": "RENAME", "name": now["name"], "registration_id": read["registration_id"],
        "same_address_as_registration": now["same_address_as_registration"],
        "opened_on": now["opened_on"], "status": now["status"],
        "representative_name": now["representative_name"], "mobile": now["mobile"]["value"],
        "email": now["email"],
    })
}

/// Every workplace of a read: one record, the records of a list, or those of its legal entities.
fn workplaces(body: &Value) -> Vec<&Value> {
    let records = body["items"]
        .as_array()
        .map_or(vec![body], |i| i.iter().collect());
    records
        .into_iter()
        .flat_map(|r| {
            r["workplaces"]
                .as_array()
                .map_or(vec![r], |w| w.iter().collect())
        })
        .collect()
}

/// A new account holding each role over one node, signed in.
async fn account(w: &mut World, grants: &[(&Value, (&str, Option<&str>))]) -> Ctx {
    let user = support::add_user(&w.pool, w.org, &[]).await;
    for (role, (kind, node)) in grants {
        w.grant(user, role, kind, *node).await;
    }
    support::ctx(&w.pool, w.org, user, &[], None).await
}

async fn get(c: &Ctx, path: &str) -> Value {
    let (status, body) = c.call("GET", path, None).await;
    assert_eq!(status, StatusCode::OK, "{path}: {body}");
    body
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_editor_of_one_workplace_keeps_its_contacts_and_sees_no_neighbours(pool: PgPool) {
    let mut w = world(pool).await;
    let (sibling, ..) = w.sibling().await;
    let wp_b: String =
        sqlx::query_scalar("SELECT id::text FROM workplaces WHERE legal_entity_id = $1::uuid")
            .bind(&w.le_b)
            .fetch_one(&w.pool)
            .await
            .unwrap();
    let places = [w.wp_a.clone(), sibling.clone(), wp_b];
    for (n, id) in places.iter().enumerate() {
        let path = format!("/api/v1/workplaces/{id}");
        let [name, mobile, email] = held(n);
        let mut body = form(&get(&w.ops, &path).await);
        for (field, value) in FIELDS.iter().zip([name, mobile, email]) {
            body[field] = json!(value);
        }
        w.ok("PUT", &path, body).await;
    }
    // The neighbour also has a change dated later, which carries the same three fields.
    let path = format!("/api/v1/workplaces/{sibling}");
    let mut later = form(&get(&w.ops, &path).await);
    let next_year = time::OffsetDateTime::now_utc().year() + 1;
    later["effective_from"] = json!(format!("{next_year}-12-01"));
    later["name"] = json!("Sibling plant 2");
    w.ok("PUT", &path, later).await;

    let lines = |level: &str| json!([{ "domain": "org", "levels": [level] }]);
    let view = w.role("Org reader", lines("view")).await;
    let edit = w.role("Org editor", lines("edit")).await;
    let (le_a, wp_a) = (w.le_a.clone(), w.wp_a.clone());
    let entity = ("LEGAL_ENTITY", Some(le_a.as_str()));
    let place = ("WORKPLACE", Some(wp_a.as_str()));
    let one_place = account(&mut w, &[(&edit, place)]).await;
    let one_entity = account(&mut w, &[(&edit, entity)]).await;
    let reader = account(&mut w, &[(&view, entity)]).await;
    let mixed = account(&mut w, &[(&view, entity), (&edit, place)]).await;

    let mut wrong = Vec::new();
    for (who, c, edits) in [
        ("edits one workplace", &one_place, Some([true, false])),
        ("edits one legal entity", &one_entity, Some([true, true])),
        ("only reads", &reader, Some([false, false])),
        // Whatever this account is offered decides what it is shown.
        ("reads the legal entity, edits one workplace", &mixed, None),
    ] {
        let mut paths = vec![
            format!("/api/v1/legal-entities/{le_a}"),
            "/api/v1/legal-entities".to_owned(),
            format!("/api/v1/legal-entities/{le_a}/workplaces"),
            "/api/v1/workplaces".to_owned(),
            format!("/api/v1/legal-entities/{le_a}?as_of={next_year}-12-31"),
        ];
        let mut offered = [false; 2];
        for (n, id) in places[..2].iter().enumerate() {
            let path = format!("/api/v1/workplaces/{id}");
            let (status, body) = c.call("GET", &path, None).await;
            if status == StatusCode::NOT_FOUND {
                continue;
            }
            offered[n] = body["can_manage"] == true;
            paths.push(path);
            let history = get(c, &format!("/api/v1/workplaces/{id}/revisions")).await;
            // The history shows the mobile number as it is stored.
            let stored = held(n).map(|text| text.replace("010-1234-", "+82101234"));
            let seen = stored.map(|text| history.to_string().contains(&text));
            if seen != [offered[n]; 3] {
                wrong.push(format!("{who}, history of workplace {n}: {seen:?}"));
            }
        }
        if edits.is_some_and(|edits| edits != offered) {
            wrong.push(format!("{who}: may change {offered:?}"));
        }
        for path in paths {
            let body = get(c, &path).await;
            let shown = workplaces(&body);
            if shown.is_empty() {
                wrong.push(format!("{who}, {path}: no workplace"));
            }
            for place in shown {
                let n = places.iter().position(|id| place["id"] == *id).unwrap();
                let states = 1 + place["scheduled"].as_array().map_or(0, Vec::len);
                let seen = held(n).map(|text| place.to_string().matches(&text).count());
                let due = [usize::from(offered[n]) * states; 3];
                if seen != due {
                    wrong.push(format!(
                        "{who}, {path}, workplace {n}: {seen:?}, not {due:?}"
                    ));
                }
            }
        }
    }

    // The press: the name changes on the values the company read gave, and the rest stays.
    let path = format!("/api/v1/workplaces/{wp_a}");
    let before = get(&w.ops, &path).await;
    let read = get(&one_place, &format!("/api/v1/legal-entities/{le_a}")).await;
    let mine = workplaces(&read)
        .into_iter()
        .find(|p| p["id"] == wp_a)
        .unwrap();
    let mut body = form(mine);
    body["name"] = json!("Head office annex");
    let (status, saved) = one_place.call("PUT", &path, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let after = get(&w.ops, &path).await;
    assert_eq!(after["current"]["name"], "Head office annex");
    for field in FIELDS {
        if after["current"][field] != before["current"][field] {
            wrong.push(format!(
                "the edit emptied {field}: {}",
                after["current"][field]
            ));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
