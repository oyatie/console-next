// SPDX-License-Identifier: LicenseRef-Proprietary
//! Changes that touch more than one unit are judged at every unit: one that reaches past a
//! workplace holder's grant is absent at every door, wherever its target lies. A dissolved
//! unit is judged where it was last placed, and a unit under a voided workplace by no
//! grant below the tenant.
use super::org_change_home::{approved, home, org_lines, set};
use super::*;

/// A change by ops, stored in `status` with `proposal`, targeting org unit `target`.
pub(super) async fn stored_change(
    w: &World,
    code: &str,
    status: &str,
    target: &str,
    proposal: Value,
) -> String {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO org_change_requests (org_id, code, kind, status, target_kind, target_ref, \
         target_label, effective_date, reason, proposal, drafted_by, idempotency_key, \
         request_fingerprint) VALUES ($1, $2, CASE WHEN $5::jsonb->0->>'op' = 'DISSOLVE_ORG_UNIT' \
         THEN 'DISSOLVE' ELSE 'REORG' END, $3, 'ORG_UNIT', $4, $2, \
         (now() AT TIME ZONE 'Asia/Seoul')::date, 'Review', $5, $6, $7, repeat('a', 64)) \
         RETURNING id",
    )
    .bind(w.org)
    .bind(code)
    .bind(status)
    .bind(target)
    .bind(proposal)
    .bind(w.ops.user.as_uuid())
    .bind(Uuid::new_v4().to_string())
    .fetch_one(&w.pool)
    .await
    .unwrap();
    id.to_string()
}

/// Ops approves and applies change `id` through the apply door.
pub(super) async fn applied(w: &World, id: &str) -> Value {
    sqlx::query("UPDATE org_change_requests SET status = 'APPROVED' WHERE id = $1::uuid")
        .bind(id)
        .execute(&w.pool)
        .await
        .unwrap();
    w.ok(
        "POST",
        &format!("/api/v1/org-changes/{id}/effectuate"),
        json!(null),
    )
    .await
}

/// A new empty department under `parent`, created through an applied org change.
pub(super) async fn department(w: &World, name: &str, parent: &str) -> String {
    let body = json!({ "kind": "DEPARTMENT", "parentId": parent, "name": name });
    let draft = w.ok("POST", "/api/v1/org-units", body).await;
    let applied = applied(w, draft["id"].as_str().unwrap()).await;
    applied["created_unit_ids"][0].as_str().unwrap().to_owned()
}

/// `ctx`'s answer at one door, without per-request correlation fields.
pub(super) async fn door(
    ctx: &Ctx,
    method: &str,
    id: &str,
    tail: &str,
    body: Option<Value>,
) -> Value {
    let uri = format!("/api/v1/org-changes/{id}{tail}");
    let (status, answer) = ctx.call(method, &uri, body).await;
    json!([status.as_u16(), world::opaque(answer)])
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_change_reaching_past_the_workplace_is_absent_at_every_door(pool: PgPool) {
    let mut w = world::world_with_lines(pool, org_lines()).await;
    let (x, y, b) = (w.dept_x.clone(), w.dept_y.clone(), w.dept_b.clone());
    let crossing = [
        stored_change(
            &w,
            "OC-2025-0081",
            "APPROVED",
            &x,
            json!([
                { "op": "MOVE_ORG_UNIT", "orgUnitId": x, "parentId": b }
            ]),
        )
        .await,
        stored_change(
            &w,
            "OC-2025-0082",
            "APPROVED",
            &x,
            json!([
                { "op": "REASSIGN_ORG_UNIT", "fromOrgUnit": x, "toOrgUnit": b, "scope": { "company": "Ganada" } }
            ]),
        )
        .await,
        stored_change(
            &w,
            "OC-2025-0083",
            "APPROVED",
            &y,
            json!([
                { "op": "DISSOLVE_ORG_UNIT", "orgUnitId": y, "mergedInto": b }
            ]),
        )
        .await,
    ];
    let inside = approved(&w, &x, "Inside due", 0).await;
    let wp_a = w.wp_a.clone();
    let reader = w.holder("WORKPLACE", Some(&wp_a)).await;

    let (page, ids) = home(&reader, "all").await;
    assert_eq!(ids, set([&inside]), "{page}");
    let (status, list) = reader.call("GET", "/api/v1/org-changes", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["total"], 1, "{list}");
    let random = Uuid::new_v4().to_string();
    let cancel = Some(json!({ "reason": "No longer needed" }));
    let missing = [
        door(&reader, "GET", &random, "", None).await,
        door(&reader, "GET", &random, "/access-moves", None).await,
        door(&reader, "POST", &random, "/effectuate", None).await,
        door(&reader, "POST", &random, "/cancel", cancel.clone()).await,
    ];
    assert_eq!(missing[0][0], 404, "{}", missing[0]);
    for id in &crossing {
        let answers = [
            door(&reader, "GET", id, "", None).await,
            door(&reader, "GET", id, "/access-moves", None).await,
            door(&reader, "POST", id, "/effectuate", None).await,
            door(&reader, "POST", id, "/cancel", cancel.clone()).await,
        ];
        assert_eq!(answers, missing, "{id}: no existence leak");
    }
    let statuses: Vec<String> =
        sqlx::query_scalar("SELECT status FROM org_change_requests WHERE id = ANY($1::uuid[])")
            .bind(crossing.to_vec())
            .fetch_all(&w.pool)
            .await
            .unwrap();
    assert_eq!(
        statuses, ["APPROVED"; 3],
        "nothing was applied or withdrawn"
    );

    // Inside its workplace the holder applies a change as before.
    let (status, applied) = reader
        .call(
            "POST",
            &format!("/api/v1/org-changes/{inside}/effectuate"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{applied}");
    assert_eq!(applied["status"], "APPLIED", "{applied}");

    // A department grant does not reach the org-change read floor on this release.
    let department = w.holder("DEPARTMENT", Some(&x)).await;
    let (page, ids) = home(&department, "all").await;
    assert!(ids.is_empty(), "{page}");
    let (status, list) = department.call("GET", "/api/v1/org-changes", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{list}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn dissolved_units_are_judged_where_they_were_placed(pool: PgPool) {
    let mut w = world::world_with_lines(pool, org_lines()).await;
    let (wp_a, x) = (w.wp_a.clone(), w.dept_x.clone());
    // An empty unit in A is created and then dissolved through the real flow.
    let gone = department(&w, "Closed team", &x).await;
    let (status, draft) = w
        .ops
        .call("DELETE", &format!("/api/v1/org-units/{gone}"), None)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    applied(&w, draft["id"].as_str().unwrap()).await;
    // A settling change that names the dissolved unit, and a legacy settling abolition
    // stored before abolitions applied on their date, whose ops run when it is archived.
    let settling = stored_change(
        &w,
        "OC-2025-0084",
        "SETTLING",
        &gone,
        json!([
            { "op": "RENAME_ORG_UNIT", "orgUnitId": gone, "name": "Closed team" }
        ]),
    )
    .await;
    let item: Uuid = sqlx::query_scalar(
        "INSERT INTO org_change_settlement_items (org_id, request_id, item_key) \
         VALUES ($1, $2::uuid, 'ASSETS') RETURNING id",
    )
    .bind(w.org)
    .bind(&settling)
    .fetch_one(&w.pool)
    .await
    .unwrap();
    let legacy_unit = department(&w, "Legacy team", &x).await;
    let legacy = stored_change(
        &w,
        "OC-2025-0085",
        "SETTLING",
        &legacy_unit,
        json!([
            { "op": "DISSOLVE_ORG_UNIT", "orgUnitId": legacy_unit }
        ]),
    )
    .await;
    let reader = w.holder("WORKPLACE", Some(&wp_a)).await;

    let (status, list) = reader.call("GET", "/api/v1/org-changes", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let listed: Vec<&str> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap())
        .collect();
    assert!(listed.contains(&settling.as_str()), "{list}");
    let uri = format!("/api/v1/org-changes/{settling}/settlement-items/{item}/complete");
    let (status, settled) = reader.call("POST", &uri, Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{settled}");
    let uri = format!("/api/v1/org-changes/{legacy}/archive");
    let (status, archived) = reader.call("POST", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{archived}");
    assert_eq!(archived["status"], "ARCHIVED", "{archived}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_unit_under_a_voided_workplace_is_out_of_every_scoped_reach(pool: PgPool) {
    let mut w = world::world_with_lines(pool, org_lines()).await;
    let x = w.dept_x.clone();
    let change = approved(&w, &x, "Under a voided workplace", 0).await;
    let le_a = w.le_a.clone();
    let reader = w.holder("LEGAL_ENTITY", Some(&le_a)).await;
    let tenant = w.holder("TENANT", None).await;
    let mut tx = w.pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE workplaces SET voided_at = now(), void_reason_code = 'DUPLICATE' \
         WHERE id = $1::uuid",
    )
    .bind(&w.wp_a)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let random = Uuid::new_v4().to_string();
    for (method, tail) in [("GET", ""), ("POST", "/effectuate")] {
        assert_eq!(
            door(&reader, method, &change, tail, None).await,
            door(&reader, method, &random, tail, None).await,
            "{method} {tail}"
        );
    }
    let (page, ids) = home(&reader, "all").await;
    assert!(!ids.contains(&change), "{page}");
    let (status, read) = tenant
        .call("GET", &format!("/api/v1/org-changes/{change}"), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{read}");
}
