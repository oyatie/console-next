// SPDX-License-Identifier: LicenseRef-Proprietary
//! Applying, settling and archiving a change, and Home's offer to apply one, need the
//! holder's apply grant at every unit the change touches, not only somewhere in its scope.
use super::org_change_home::{approved, home, org_lines, org_rows, set};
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
            "조직 조회",
            json!([{ "domain": "org", "levels": ["view"] }]),
        )
        .await;
    let edit = w
        .role(
            "조직 편집",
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
}
