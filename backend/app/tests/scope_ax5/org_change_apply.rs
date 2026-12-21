// SPDX-License-Identifier: LicenseRef-Proprietary
//! Applying, settling and archiving a change, and Home's offer to apply one, need the
//! holder's apply grant at every unit the change touches, not only somewhere in its scope.
//! The remaining doors keep a scoped holder inside its grants too: a revision cannot name a
//! request beyond them, one stored request this release cannot read hides only itself,
//! and the change list summarises only the page it returns.
use super::org_change_home::{approved, home, org_lines, org_rows, set};
use super::org_change_nodes::{door, stored_change};
use super::*;

/// An approved change by ops that targets legal entity A itself, in `status`.
pub(super) async fn entity_change(w: &World, code: &str, status: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO org_change_requests (org_id, code, kind, status, target_kind, target_ref, \
         target_label, effective_date, reason, proposal, drafted_by, idempotency_key, \
         request_fingerprint) VALUES ($1, $2, 'REORG', $3, 'ENTITY', $4, 'Entity change', \
         (now() AT TIME ZONE 'Asia/Seoul')::date, 'Review', '[]', $5, $6, repeat('a', 64)) \
         RETURNING id",
    )
    .bind(w.org)
    .bind(code)
    .bind(status)
    .bind(&w.le_a)
    .bind(w.ops.user.as_uuid())
    .bind(Uuid::new_v4().to_string())
    .fetch_one(&w.pool)
    .await
    .unwrap()
}

/// A holder who reads org changes over legal entity A and applies them over its
/// workplace only, so it reads a change to the entity node but may not apply it.
pub(super) async fn split_holder(w: &mut World) -> Ctx {
    let user = support::add_user(&w.pool, w.org, &[]).await;
    let view = w
        .role(
            "Org reader",
            json!([{ "domain": "org", "levels": ["view"] }]),
        )
        .await;
    let edit = w
        .role(
            "Org editor",
            json!([{ "domain": "org", "levels": ["edit"] }]),
        )
        .await;
    let (le_a, wp_a) = (w.le_a.clone(), w.wp_a.clone());
    w.grant(user, &view, "LEGAL_ENTITY", Some(&le_a)).await;
    w.grant(user, &edit, "WORKPLACE", Some(&wp_a)).await;
    support::ctx(&w.pool, w.org, user, &[], None).await
}

/// Home offers to apply another's change only when the holder may apply it at every node
/// it touches, not merely read it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn home_offers_to_apply_only_where_the_apply_grant_reaches(pool: PgPool) {
    let mut w = world::world_with_lines(pool, org_lines()).await;
    let x = w.dept_x.clone();
    let inside = approved(&w, &x, "Inside due", 0).await;
    let entity = entity_change(&w, "OC-2026-0090", "APPROVED").await;
    let holder = split_holder(&mut w).await;

    let (status, list) = holder.call("GET", "/api/v1/org-changes", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["total"], 2, "both changes are readable: {list}");
    let (page, ids) = home(&holder, "all").await;
    assert_eq!(ids, set([&inside]), "{page}");
    let row = org_rows(&page).next().unwrap();
    assert_eq!(row["kind"], "org_change_apply", "{row}");
    assert!(!page.to_string().contains(&entity.to_string()), "{page}");
}

/// Applying, settling and archiving a change the holder may read but not apply at every
/// node is refused as a missing grant, and nothing changes. A tenant-wide grant applies it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_apply_doors_need_the_apply_grant_at_every_node_of_the_change(pool: PgPool) {
    let mut w = world::world_with_lines(pool, org_lines()).await;
    let due = entity_change(&w, "OC-2026-0090", "APPROVED").await;
    let settling = entity_change(&w, "OC-2026-0091", "SETTLING").await;
    let settled = entity_change(&w, "OC-2026-0092", "SETTLING").await;
    let item: Uuid = sqlx::query_scalar(
        "INSERT INTO org_change_settlement_items (org_id, request_id, item_key) \
         VALUES ($1, $2, 'ASSETS') RETURNING id",
    )
    .bind(w.org)
    .bind(settling)
    .fetch_one(&w.pool)
    .await
    .unwrap();
    let holder = split_holder(&mut w).await;

    let mut answers = Vec::new();
    for (id, tail, body) in [
        (due, "effectuate".to_owned(), None),
        (
            settling,
            format!("settlement-items/{item}/complete"),
            Some(json!({})),
        ),
        (settled, "archive".to_owned(), None),
    ] {
        let uri = format!("/api/v1/org-changes/{id}/{tail}");
        let (status, answer) = holder.call("POST", &uri, body).await;
        answers.push(json!([status.as_u16(), answer["error"]["code"]]));
    }
    let after: Vec<String> = sqlx::query_scalar(
        "SELECT status || ':' || (SELECT count(*) FROM org_change_settlement_items i \
           WHERE i.request_id = r.id AND i.done) FROM org_change_requests r \
         WHERE r.id = ANY($1) ORDER BY r.code",
    )
    .bind(vec![due, settling, settled])
    .fetch_all(&w.pool)
    .await
    .unwrap();
    let refused = json!([403, "org_change.refuse.missing_grant"]);
    assert_eq!(
        json!({ "answers": answers, "after": after }),
        json!({
            "answers": [refused, refused, refused],
            "after": ["APPROVED:0", "SETTLING:0", "SETTLING:0"],
        })
    );

    let tenant = w.holder("TENANT", None).await;
    let uri = format!("/api/v1/org-changes/{due}/effectuate");
    let (status, applied) = tenant.call("POST", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{applied}");

    // A built-in role with no grant rows still applies where the tenant routes no approval.
    let fresh = entity_change(&w, "OC-2026-0093", "APPROVED").await;
    let legacy = support::add_user(&w.pool, w.org, &["ADMIN"]).await;
    let legacy = support::ctx(&w.pool, w.org, legacy, &["ADMIN"], None).await;
    let uri = format!("/api/v1/org-changes/{fresh}/effectuate");
    let (status, applied) = legacy.call("POST", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{applied}");
}

/// Cancelling needs the draft or apply grant at every unit a change touches: a holder that
/// reads the whole tenant but edits one workplace cancels a move inside it, not one out of it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn cancelling_needs_the_grant_at_every_unit_the_change_touches(pool: PgPool) {
    let mut w = world::world_with_lines(pool, org_lines()).await;
    let (x, y, b) = (w.dept_x.clone(), w.dept_y.clone(), w.dept_b.clone());
    let leaving = json!([{ "op": "MOVE_ORG_UNIT", "orgUnitId": x, "parentId": b }]);
    let leaving = stored_change(&w, "OC-2025-0087", "APPROVED", &x, leaving).await;
    let staying = json!([{ "op": "MOVE_ORG_UNIT", "orgUnitId": x, "parentId": y }]);
    let staying = stored_change(&w, "OC-2025-0088", "APPROVED", &x, staying).await;
    let user = support::add_user(&w.pool, w.org, &[]).await;
    let view = json!([{ "domain": "org", "levels": ["view"] }]);
    let view = w.role("Org reader", view).await;
    let edit = w.role("Org editor", org_lines()).await;
    let wp_a = w.wp_a.clone();
    w.grant(user, &view, "TENANT", None).await;
    w.grant(user, &edit, "WORKPLACE", Some(&wp_a)).await;
    let holder = support::ctx(&w.pool, w.org, user, &[], None).await;

    let mut answers = Vec::new();
    for id in [&leaving, &staying] {
        let uri = format!("/api/v1/org-changes/{id}/cancel");
        let reason = Some(json!({ "reason": "Plan changed" }));
        let (status, answer) = holder.call("POST", &uri, reason).await;
        answers.push(json!([status.as_u16(), answer["error"]["code"]]));
    }
    let after: Vec<String> = sqlx::query_scalar(
        "SELECT status FROM org_change_requests WHERE id::text = ANY($1) ORDER BY code",
    )
    .bind(vec![leaving, staying])
    .fetch_all(&w.pool)
    .await
    .unwrap();
    assert_eq!(
        json!({ "answers": answers, "after": after }),
        json!({
            "answers": [[404, "org_change.refuse.missing_grant"], [200, null]],
            "after": ["APPROVED", "CANCELLED"],
        })
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_revision_of_a_request_beyond_the_grant_is_refused_as_missing(pool: PgPool) {
    let mut w = world::world_with_lines(pool, org_lines()).await;
    let (x, b) = (w.dept_x.clone(), w.dept_b.clone());
    let outside = approved(&w, &b, "Outside rejected", 0).await;
    sqlx::query("UPDATE org_change_requests SET status = 'REJECTED' WHERE id = $1::uuid")
        .bind(&outside)
        .execute(&w.pool)
        .await
        .unwrap();
    let wp_a = w.wp_a.clone();
    let reader = w.holder("WORKPLACE", Some(&wp_a)).await;
    let revision = |prior: &str| {
        json!({
            "kind": "REORG",
            "target": { "kind": "ORG_UNIT", "ref": x, "label": "Inside revision" },
            "effectiveDate": support::today_kst(),
            "reason": "Revised",
            "proposal": [{ "op": "RENAME_ORG_UNIT", "orgUnitId": x, "name": "Inside revision" }],
            "supersedesId": prior,
        })
    };
    let before = support::count(&w.pool, "org_change_requests", w.org).await;
    let mut answers = Vec::new();
    for prior in [outside.clone(), Uuid::new_v4().to_string()] {
        let (status, answer) = reader
            .call("POST", "/api/v1/org-changes", Some(revision(&prior)))
            .await;
        answers.push(json!([status.as_u16(), world::opaque(answer)]));
    }
    assert_eq!(answers[0], answers[1], "no existence leak");
    assert_eq!(answers[0][0], 404, "{}", answers[0]);
    assert_eq!(
        support::count(&w.pool, "org_change_requests", w.org).await,
        before
    );
    // The rejected request stays with its drafter to revise.
    let (page, ids) = home(&w.ops, "all").await;
    assert!(ids.contains(&outside), "{page}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn one_unreadable_stored_request_hides_only_itself(pool: PgPool) {
    let mut w = world::world_with_lines(pool, org_lines()).await;
    let x = w.dept_x.clone();
    let inside = approved(&w, &x, "Inside due", 0).await;
    let unreadable = stored_change(
        &w,
        "OC-2025-0086",
        "APPROVED",
        &x,
        json!([
            { "op": "RETIRED_OP", "orgUnitId": x }
        ]),
    )
    .await;
    let wp_a = w.wp_a.clone();
    let reader = w.holder("WORKPLACE", Some(&wp_a)).await;

    let (status, list) = reader.call("GET", "/api/v1/org-changes", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["total"], 1, "{list}");
    assert_eq!(list["items"][0]["id"], inside.as_str(), "{list}");
    let (page, ids) = home(&reader, "all").await;
    assert_eq!(page["unavailable"], json!([]), "{page}");
    assert_eq!(ids, set([&inside]), "{page}");
    let (status, _) = reader
        .call("GET", &format!("/api/v1/org-changes/{unreadable}"), None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // A tenant-wide list leaves it out the same way.
    let (status, list) = w.ops.call("GET", "/api/v1/org-changes", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert!(!list.to_string().contains(&unreadable), "{list}");
    // Cancelling it is answered as cancelling a missing request is.
    let reason = || Some(json!({ "reason": "Plan changed" }));
    let missing = Uuid::new_v4().to_string();
    let cancel = door(&reader, "POST", &unreadable, "/cancel", reason()).await;
    assert_eq!(
        cancel,
        door(&reader, "POST", &missing, "/cancel", reason()).await
    );
    assert_eq!(cancel[0], 404, "{cancel}");
}

/// Counts the audit rows the runtime role reads, so a test can see how many requests a
/// read summarised: each summary looks up its request's latest audited command.
async fn count_audit_reads(pool: &PgPool) {
    for sql in [
        "CREATE SEQUENCE audit_reads",
        "GRANT USAGE, UPDATE ON SEQUENCE audit_reads TO console_rt",
        "CREATE FUNCTION audit_read() RETURNS boolean LANGUAGE sql VOLATILE \
         AS 'SELECT nextval(''audit_reads'') > 0'",
        "CREATE POLICY count_reads ON audit_events AS RESTRICTIVE FOR SELECT \
         TO console_rt USING (audit_read())",
    ] {
        sqlx::query(sql).execute(pool).await.unwrap();
    }
}

async fn audit_reads(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT CASE WHEN is_called THEN last_value ELSE 0 END FROM audit_reads")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_scoped_list_summarises_only_the_page_it_returns(pool: PgPool) {
    let mut w = world::world_with_lines(pool, org_lines()).await;
    let (x, b) = (w.dept_x.clone(), w.dept_b.clone());
    for n in 0..12 {
        approved(&w, &b, &format!("Outside {n}"), 7).await;
    }
    let inside = approved(&w, &x, "Inside", 7).await;
    let wp_a = w.wp_a.clone();
    let reader = w.holder("WORKPLACE", Some(&wp_a)).await;
    count_audit_reads(&w.pool).await;

    let before = audit_reads(&w.pool).await;
    let (status, list) = reader
        .call("GET", "/api/v1/org-changes?limit=1", None)
        .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let read = audit_reads(&w.pool).await - before;
    assert_eq!(list["total"], 1, "{list}");
    assert_eq!(list["items"][0]["id"], inside.as_str(), "{list}");
    // The one listed request's audit rows, not the twelve outside the grant.
    assert!(read <= 3, "{read} audit rows read for a page of one");
}
