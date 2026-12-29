// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who meets a leave request, and what they are shown.
use crate::support::{call_json, role_pool};
use crate::world::*;
use console_kernel_core::OrgId;
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_request_reaches_its_approver_and_is_approved_in_one_decision(owner: PgPool) {
    let w = world(owner).await;
    let id = w
        .request(&w.requester, "2026-07-16", "2026-07-20", None)
        .await;
    let half = w
        .request(&w.teammate, "2026-07-16", "2026-07-16", Some("pm"))
        .await;

    let (_, page) = w.call(&w.lead, "GET", PENDING, None).await;
    assert_eq!(page["counts"]["pending"], 2, "{page}");
    let row = |id: &str| {
        let items = page["items"].as_array().unwrap();
        items.iter().find(|item| item["id"] == *id).unwrap()
    };
    let (row, other) = (row(&id), row(&half));
    let shown = &other["leave"];
    // Both start in July and were filed within the same second.
    assert_ne!(row["document_no"], other["document_no"]);
    assert_eq!(row["title"], "Requester");
    assert_eq!(row["revision"], 1);
    assert_eq!(row["decision_refusal"], Value::Null);
    let leave = &row["leave"];
    assert_eq!(leave["charge_units"], "2.000000");
    assert_eq!(leave["remaining_units"], "15.000000");
    assert_eq!(leave["remaining_after_units"], "13.000000");
    assert_eq!(
        (&leave["unit"], &leave["workplace"]),
        (&json!("Product"), &json!("HQ"))
    );
    assert_eq!(
        (&leave["unit_headcount"], &leave["others_away"]),
        (&json!(4), &json!(1))
    );
    assert_eq!(
        (
            &shown["leave_type"],
            &shown["partial_day_period"],
            &shown["charge_units"]
        ),
        (&json!("half_day"), &json!("pm"), &json!("0.500000"))
    );

    // Home counts the same two, linked to the same documents.
    let (status, home) = w
        .call(&w.lead, "GET", "/api/v1/me/action-inbox", None)
        .await;
    assert_eq!(status, StatusCode::OK, "{home}");
    let todos: Vec<_> = home["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["kind"] == "leave_request")
        .collect();
    assert_eq!(todos.len(), 2, "{home}");
    assert!(
        todos.iter().any(|i| i["links"][0]["id"] == json!(id)
            && i["context"]["leave"]["start_date"] == "2026-07-16")
    );

    let document = w.open(&w.lead, &id).await;
    let days = document["leave"]["days"].as_array().unwrap();
    assert_eq!(days.len(), 5);
    assert_eq!(
        (
            &days[0]["scheduled_minutes"],
            &days[0]["charge_units"],
            &days[0]["others_away"]
        ),
        (&json!(480), &json!("1.000000"), &json!(1))
    );
    assert_eq!(
        (&days[1]["day_off"], &days[1]["charge_units"]),
        (&json!("public_holiday"), &json!("0.000000"))
    );
    assert_eq!(document["leave"]["others"][0]["name"], "Teammate");
    assert_eq!(document["my_actions"]["kind"], "approve");

    let (status, receipt) = w.decide(&w.lead, &id, &document, "APPROVE", "").await;
    assert_eq!(
        (status, &receipt["status"]),
        (StatusCode::OK, &json!("APPROVED")),
        "{receipt}"
    );
    assert_eq!(w.status(&id).await, ("approved".into(), 2));
    assert_eq!(w.pending(&w.lead).await, [half]);
    let (_, mine) = w
        .call(
            &w.requester,
            "GET",
            "/api/v1/approvals?box=completed&source=leave",
            None,
        )
        .await;
    assert_eq!(mine["items"][0]["status"]["key"], "APPROVED", "{mine}");
}

/// Whoever has twelve to decide meets the leave that starts first at the top, page by page and on
/// Home alike; what is decided reads newest first, as everywhere.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_leave_that_starts_first_waits_at_the_top(owner: PgPool) {
    let w = world(owner).await;
    let mut ids = Vec::new();
    for day in ["2026-07-15", "2026-07-06", "2026-07-22", "2026-07-08"] {
        ids.push(w.request(&w.requester, day, day, None).await);
    }
    // Asked for later than the other request of that day, by more than the order can tell apart.
    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    let day = "2026-07-08";
    ids.push(w.request(&w.teammate, day, day, None).await);
    let sooner = [&ids[1], &ids[3], &ids[4], &ids[0], &ids[2]];
    assert_eq!(w.pending(&w.lead).await, sooner.map(Clone::clone));
    let (_, home) = w
        .call(&w.lead, "GET", "/api/v1/me/action-inbox", None)
        .await;
    let waiting: Vec<_> = home["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["kind"] == "leave_request")
        .collect();
    let on_home: Vec<_> = waiting.iter().map(|i| &i["id"]).collect();
    assert_eq!(on_home, sooner, "{home}");
    // The end of that day in Seoul, and gone by.
    let due = waiting[0]["due"].as_str().unwrap();
    assert!(due.starts_with("2026-07-06T14:59:59"), "{home}");
    assert_eq!(waiting[0]["dueTone"], "danger", "{home}");
    let (mut met, mut cursor) = (Vec::new(), String::new());
    while met.len() < 5 {
        let uri = format!("{PENDING}&limit=1{cursor}");
        let (_, page) = w.call(&w.lead, "GET", &uri, None).await;
        met.push(page["items"][0]["id"].as_str().unwrap().to_owned());
        cursor = format!("&cursor={}", page["next_cursor"].as_str().unwrap_or(""));
    }
    assert_eq!(met, sooner.map(Clone::clone));
    let (_, mine) = w
        .call(
            &w.requester,
            "GET",
            "/api/v1/approvals?box=requested&source=leave",
            None,
        )
        .await;
    assert_eq!(mine["items"][0]["id"], json!(ids[3]), "newest first");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn only_an_approver_whose_scope_holds_the_person_sees_or_decides(owner: PgPool) {
    let w = world(owner).await;
    let id = w
        .request(&w.requester, "2026-07-06", "2026-07-06", None)
        .await;
    let entity: Uuid = one(&w.owner, "SELECT id FROM legal_entities WHERE org_id = $1").await;
    let workplace: Uuid = one(&w.owner, "SELECT id FROM workplaces WHERE org_id = $1").await;
    let unit = |name: &'static str| {
        let owner = w.owner.clone();
        async move {
            sqlx::query_scalar::<_, Uuid>(
                "SELECT org_unit_id FROM org_unit_revisions WHERE attributes->>'name' = $1",
            )
            .bind(name)
            .fetch_one(&owner)
            .await
            .unwrap()
        }
    };
    let (own_unit, other_unit) = (unit("Product").await, unit("Sales").await);
    place_units(&w.owner).await;
    let other_entity = Uuid::new_v4();
    sqlx::query("INSERT INTO legal_entities (org_id, id, needs_confirmation, created_change_mode) VALUES ($1, $2, true, 'MIGRATION')")
        .bind(OrgId::one().as_uuid()).bind(other_entity).execute(&w.owner).await.unwrap();
    let other_workplace = Uuid::new_v4();
    sqlx::query("INSERT INTO workplaces (org_id, id, legal_entity_id, needs_confirmation, created_change_mode) VALUES ($1, $2, $3, true, 'MIGRATION')")
        .bind(OrgId::one().as_uuid()).bind(other_workplace).bind(other_entity).execute(&w.owner).await.unwrap();

    let seen = w.open(&w.lead, &id).await;
    for (name, scope) in [
        ("entity", Scope::Entity(other_entity)),
        ("workplace", Scope::Workplace(other_workplace)),
        ("unit", Scope::Unit(other_unit)),
    ] {
        let outsider = w.approver(name, &scope).await;
        let (_, page) = w.call(&outsider, "GET", PENDING, None).await;
        assert_eq!(
            (&page["items"], &page["counts"]["pending"]),
            (&json!([]), &json!(0)),
            "{name}: {page}"
        );
        let (_, home) = w
            .call(&outsider, "GET", "/api/v1/me/action-inbox", None)
            .await;
        assert!(
            !home.to_string().contains("leave_request"),
            "{name}: {home}"
        );
        let (status, _) = w
            .call(&outsider, "GET", &format!("/api/v1/approvals/{id}"), None)
            .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{name}");
        let (status, _) = w.decide(&outsider, &id, &seen, "APPROVE", "").await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{name}");
        let bulk = json!({ "items": [{ "id": id, "revision": 1, "decision": "APPROVE" }] });
        let (_, result) = w
            .call(
                &outsider,
                "POST",
                "/api/v1/approvals/bulk-decision",
                Some(bulk),
            )
            .await;
        assert_eq!(
            result["results"][0]["error_code"], "not_found",
            "{name}: {result}"
        );
    }
    assert_eq!(
        w.status(&id).await,
        ("pending".into(), 0),
        "a refusal writes nothing"
    );
    // A colleague with no grant meets the request nowhere either.
    assert!(w.pending(&w.teammate).await.is_empty());

    for (name, scope) in [
        ("in entity", Scope::Entity(entity)),
        ("in workplace", Scope::Workplace(workplace)),
        ("in unit", Scope::Unit(own_unit)),
    ] {
        let insider = w.approver(name, &scope).await;
        assert_eq!(
            w.pending(&insider).await,
            std::slice::from_ref(&id),
            "{name}"
        );
    }
    let approver = w.approver("decides", &Scope::Unit(own_unit)).await;
    let (status, receipt) = w
        .decide(&approver, &id, &w.open(&approver, &id).await, "APPROVE", "")
        .await;
    assert_eq!(status, StatusCode::OK, "{receipt}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn nothing_shows_leave_until_it_is_released(owner: PgPool) {
    let w = world(owner).await;
    let id = w
        .request(&w.requester, "2026-07-06", "2026-07-06", None)
        .await;
    let held = router(
        role_pool(&w.owner, "console_rt").await,
        role_pool(&w.owner, "console_leave_cmd").await,
        &w.keys,
        "approvals",
    );
    let read = |uri: String| {
        let (app, token) = (held.clone(), w.lead.clone());
        async move { call_json(app, "GET", &uri, Some(&token), None, &[]).await }
    };
    let (status, _, page) = read(PENDING.to_owned()).await;
    assert_eq!(
        (status, &page["counts"]["pending"], &page["items"]),
        (StatusCode::OK, &json!(0), &json!([]))
    );
    assert_eq!(
        read(format!("/api/v1/approvals/{id}")).await.0,
        StatusCode::NOT_FOUND
    );
    let home = read("/api/v1/me/action-inbox".to_owned()).await.2;
    assert!(!home.to_string().contains("leave_request"), "{home}");

    let path = format!(
        "/api/v2/leave/requests/{}/withdraw",
        id.trim_start_matches("leave:")
    );
    let (status, _, body) =
        call_json(held.clone(), "POST", &path, Some(&w.requester), None, &[]).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    // Nor does Home name leave whose page is still closed.
    let closed = router(
        role_pool(&w.owner, "console_rt").await,
        role_pool(&w.owner, "console_leave_cmd").await,
        &w.keys,
        "leave-approval-grants",
    );
    let (_, _, home) = call_json(
        closed,
        "GET",
        "/api/v1/me/action-inbox",
        Some(&w.lead),
        None,
        &[],
    )
    .await;
    assert!(!home.to_string().contains("leave_request"), "{home}");
}
