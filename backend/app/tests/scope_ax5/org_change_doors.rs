// SPDX-License-Identifier: LicenseRef-Proprietary
//! The remaining doors keep a scoped holder inside its grants: a revision cannot name a
//! request beyond them, one stored request this release cannot read hides only itself,
//! and the change list summarises only the page it returns.
use super::org_change_home::{approved, home, org_lines, set};
use super::org_change_nodes::stored_change;
use super::*;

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
