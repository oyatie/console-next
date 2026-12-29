// SPDX-License-Identifier: LicenseRef-Proprietary
//! A workplace-scoped admin reads the records of its own workplace and of the legal entity above
//! it. A sibling workplace, another legal entity, their units and branches read as ids that do not
//! exist, and the lists name nothing outside the grant. The ops account still reads it all.
use std::collections::BTreeSet;

use super::*;

#[path = "workplace_fields.rs"]
mod workplace_fields;

fn lines() -> Value {
    json!([{ "domain": "hr_basic", "levels": ["edit"] }, { "domain": "org", "levels": ["edit"] }])
}

/// Where in `v` the string `needle` appears.
fn paths_with(v: &Value, needle: &str, at: &str, out: &mut Vec<String>) {
    match v {
        Value::String(s) if s.contains(needle) => out.push(at.to_owned()),
        Value::Array(a) => a
            .iter()
            .enumerate()
            .for_each(|(i, x)| paths_with(x, needle, &format!("{at}/{i}"), out)),
        Value::Object(o) => o
            .iter()
            .for_each(|(k, x)| paths_with(x, needle, &format!("{at}/{k}"), out)),
        _ => {}
    }
}

async fn text(pool: &PgPool, sql: &'static str, id: &str) -> String {
    sqlx::query_scalar(sql)
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_workplace_holder_reads_only_records_inside_its_workplace(pool: PgPool) {
    let mut w = world::world_with_lines(pool, lines()).await;
    let (sibling_wp, sibling_unit, _) = w.sibling().await;
    let wp_a = w.wp_a.clone();
    let site = w.holder("WORKPLACE", Some(&wp_a)).await;
    const WP_OF: &str = "SELECT id::text FROM workplaces WHERE legal_entity_id = $1::uuid";
    const BRANCH_OF: &str = "SELECT default_branch_id::text FROM workplaces WHERE id = $1::uuid";
    let wp_b = text(&w.pool, WP_OF, &w.le_b).await;
    let sibling_branch = text(&w.pool, BRANCH_OF, &sibling_wp).await;
    let random = Uuid::new_v4().to_string();

    // By id: every record outside the grant answers as a random id does.
    let mut leaks = Vec::new();
    for (path, outside) in [
        ("/api/v1/workplaces/{}/close-plan", vec![&sibling_wp, &wp_b]),
        (
            "/api/v1/workplaces/{}/end-options",
            vec![&sibling_wp, &wp_b],
        ),
        ("/api/v1/workplaces/{}/revisions", vec![&sibling_wp, &wp_b]),
        ("/api/v1/legal-entities/{}/end-options", vec![&w.le_b]),
        ("/api/v1/legal-entities/{}/revisions", vec![&w.le_b]),
        (
            "/api/v1/org-structure/units/{}/end-options",
            vec![&sibling_unit, &w.dept_b],
        ),
        ("/api/v1/org-units/{}", vec![&sibling_unit, &w.dept_b]),
        ("/api/v1/branches/{}", vec![&sibling_branch, &w.branch_b]),
    ] {
        let (missing, none) = site.call("GET", &path.replace("{}", &random), None).await;
        if missing != StatusCode::NOT_FOUND {
            leaks.push(format!("{path} random id: {missing} {none}"));
        }
        for id in outside {
            let (status, answer) = site.call("GET", &path.replace("{}", id), None).await;
            if status != missing || world::opaque(answer.clone()) != world::opaque(none.clone()) {
                leaks.push(format!(
                    "{path} {id}: {status} {answer} (random: {missing})"
                ));
            }
        }
    }

    // The lists name nothing outside the grant, by id or by name.
    let (_, b_entity) = w
        .ops
        .call("GET", &format!("/api/v1/legal-entities/{}", w.le_b), None)
        .await;
    let (_, b_workplace) = w
        .ops
        .call("GET", &format!("/api/v1/workplaces/{wp_b}"), None)
        .await;
    let b_names = [
        b_entity["current"]["name"].as_str().unwrap().to_owned(),
        b_workplace["current"]["name"].as_str().unwrap().to_owned(),
        "Sibling plant".to_owned(),
    ];
    let names = [
        &sibling_wp,
        &wp_b,
        &w.le_b,
        &sibling_unit,
        &w.dept_b,
        &sibling_branch,
        &w.branch_b,
        &b_names[0],
        &b_names[1],
        &b_names[2],
    ];
    for path in [
        "/api/v1/org-structure/batches",
        "/api/v1/entity-setup/batches",
        "/api/v1/branches",
        "/api/v1/legal-entities",
        "/api/v1/workplaces",
    ] {
        let (status, body) = site.call("GET", path, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        for id in names {
            let mut at = Vec::new();
            paths_with(&body, id, "", &mut at);
            if !at.is_empty() {
                leaks.push(format!("{path} names {id} at {at:?}"));
            }
        }
    }
    // A holder at the sibling workplace does not learn the head office above it.
    let sibling = w.holder("WORKPLACE", Some(&sibling_wp)).await;
    for path in [
        "/api/v1/legal-entities",
        "/api/v1/workplaces",
        "/api/v1/branches",
    ] {
        let (status, body) = sibling.call("GET", path, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        for id in [&wp_a, &w.branch_a] {
            let mut at = Vec::new();
            paths_with(&body, id, "", &mut at);
            if !at.is_empty() {
                leaks.push(format!("{path} names the head office {id} at {at:?}"));
            }
        }
    }
    assert!(leaks.is_empty(), "{leaks:#?}");

    // Its own records and the legal entity above it stay readable.
    for path in [
        format!("/api/v1/workplaces/{wp_a}/close-plan"),
        format!("/api/v1/workplaces/{wp_a}/end-options"),
        format!("/api/v1/workplaces/{wp_a}/revisions"),
        format!("/api/v1/legal-entities/{}/end-options", w.le_a),
        format!("/api/v1/legal-entities/{}/revisions", w.le_a),
        format!("/api/v1/org-structure/units/{}/end-options", w.dept_x),
        format!("/api/v1/branches/{}", w.branch_a),
    ] {
        let (status, body) = site.call("GET", &path, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
    }
    let (_, batches) = site
        .call("GET", "/api/v1/org-structure/batches", None)
        .await;
    assert!(batches.to_string().contains(&w.dept_x), "{batches}");
    let (_, branches) = site.call("GET", "/api/v1/branches", None).await;
    let seen: BTreeSet<&str> = branches
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["id"].as_str().unwrap())
        .collect();
    assert!(seen.contains(w.branch_a.as_str()), "{branches}");

    // Ops reads every record and list in full.
    for path in [
        format!("/api/v1/workplaces/{sibling_wp}/end-options"),
        format!("/api/v1/legal-entities/{}/revisions", w.le_b),
        format!("/api/v1/org-structure/units/{}/end-options", w.dept_b),
        format!("/api/v1/branches/{}", w.branch_b),
    ] {
        let (status, body) = w.ops.call("GET", &path, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
    }
    let (_, all) = w.ops.call("GET", "/api/v1/branches", None).await;
    assert!(all.to_string().contains(&w.branch_b), "{all}");
    let (_, entities) = w.ops.call("GET", "/api/v1/legal-entities", None).await;
    assert!(entities.to_string().contains(&wp_b), "{entities}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_history_offers_an_undo_only_to_whoever_may_do_it(pool: PgPool) {
    const BATCHES: &str = "/api/v1/org-structure/batches";
    let mut w = world::world_in_setup(pool, lines()).await;
    let wp_a = w.wp_a.clone();
    let site = w.holder("WORKPLACE", Some(&wp_a)).await;
    let (status, body) = site.call("GET", BATCHES, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body["items"].as_array().unwrap();
    assert!(!items.is_empty(), "{body}");
    for batch in items {
        let undo = format!("{BATCHES}/{}/undo", batch["id"].as_str().unwrap());
        assert_eq!(batch["undo_blocked_by"], "SCOPE", "{batch}");
        let (status, refusal) = site.call("GET", &undo, None).await;
        assert_eq!(
            (status, code(&refusal)),
            (StatusCode::FORBIDDEN, "scope_tenant_wide_only")
        );
    }

    // Whoever may undo them is told what stands in the way, if anything does.
    let (_, all) = w.ops.call("GET", BATCHES, None).await;
    assert!(all["items"].as_array().unwrap().len() >= items.len());
    assert!(!all.to_string().contains("SCOPE"), "{all}");
    let undo = format!("{BATCHES}/{}/undo", items[0]["id"].as_str().unwrap());
    let (status, _) = w.ops.call("GET", &undo, None).await;
    assert_ne!(status, StatusCode::FORBIDDEN);
}
