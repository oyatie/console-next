// SPDX-License-Identifier: LicenseRef-Proprietary
//! An org-change holder whose grant stops at one workplace meets only that workplace's
//! changes: on Home (rows, totals and the upcoming strip), in the change list, and at
//! the doors that read or apply one change. A change outside reads exactly as a missing
//! one. Such a holder is not told who drafted a change, except when it drafted it. A
//! tenant-wide grant and the ops account meet every change and its drafter.
use std::collections::BTreeSet;

use super::*;

const INBOX: &str = "/api/v1/me/action-inbox";

pub(super) fn org_lines() -> Value {
    json!([{ "domain": "hr_basic", "levels": ["edit"] }, { "domain": "org", "levels": ["edit"] }])
}

/// Ops drafts a rename of `unit`, which is then approved to take effect `days` from today.
pub(super) async fn approved(w: &World, unit: &str, name: &str, days: i32) -> String {
    let uri = format!("/api/v1/org-units/{unit}");
    let (status, draft) = w
        .ops
        .call("PATCH", &uri, Some(json!({ "name": name })))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let id = draft["id"].as_str().unwrap().to_owned();
    sqlx::query(
        "UPDATE org_change_requests SET status = 'APPROVED', \
         effective_date = (now() AT TIME ZONE 'Asia/Seoul')::date + $2 WHERE id = $1::uuid",
    )
    .bind(&id)
    .bind(days)
    .execute(&w.pool)
    .await
    .unwrap();
    id
}

/// `ctx`'s Home under `filter`, and the org changes its rows name.
pub(super) async fn home(ctx: &Ctx, filter: &str) -> (Value, BTreeSet<String>) {
    let uri = format!("{INBOX}?filter={filter}");
    let (status, page) = ctx.call("GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    let ids = org_rows(&page)
        .map(|item| item["id"].as_str().unwrap()["org_change:".len()..].to_owned())
        .collect();
    (page, ids)
}

pub(super) fn org_rows(page: &Value) -> impl Iterator<Item = &Value> {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["id"].as_str().unwrap().starts_with("org_change:"))
}

pub(super) fn set<const N: usize>(ids: [&String; N]) -> BTreeSet<String> {
    ids.into_iter().cloned().collect()
}

/// The workplace holder over A, ops' approved changes inside A (scheduled, due) and
/// outside it (scheduled, due), and a draft of the holder's own inside A.
struct Seeded {
    w: World,
    reader: Ctx,
    inside: [String; 2],
    outside: [String; 2],
    own: String,
}

async fn seeded(pool: PgPool) -> Seeded {
    let mut w = world::world_with_lines(pool, org_lines()).await;
    let (x, y, b) = (w.dept_x.clone(), w.dept_y.clone(), w.dept_b.clone());
    let inside = [
        approved(&w, &x, "Inside scheduled", 7).await,
        approved(&w, &y, "Inside due", 0).await,
    ];
    let outside = [
        approved(&w, &b, "Outside scheduled", 7).await,
        approved(&w, &b, "Outside due", 0).await,
    ];
    let wp_a = w.wp_a.clone();
    let reader = w.holder("WORKPLACE", Some(&wp_a)).await;
    let uri = format!("/api/v1/org-units/{y}");
    let (status, own) = reader
        .call("PATCH", &uri, Some(json!({ "name": "Reader draft" })))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{own}");
    let own = own["id"].as_str().unwrap().to_owned();
    Seeded {
        w,
        reader,
        inside,
        outside,
        own,
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn home_shows_a_workplace_org_holder_only_its_workplace_changes(pool: PgPool) {
    let Seeded {
        mut w,
        reader,
        inside,
        outside,
        own,
    } = seeded(pool).await;
    // Approval over the workplace reaches no change outside it either.
    let approve = w
        .role(
            "Org approver",
            json!([{ "domain": "org", "levels": ["approve"] }]),
        )
        .await;
    let (wp_a, b) = (w.wp_a.clone(), w.dept_b.clone());
    w.grant(reader.user, &approve, "WORKPLACE", Some(&wp_a))
        .await;
    let pending = approved(&w, &b, "Outside pending", 7).await;
    sqlx::query("UPDATE org_change_requests SET status = 'IN_APPROVAL' WHERE id = $1::uuid")
        .bind(&pending)
        .execute(&w.pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO org_change_approval_steps (org_id, request_id, step_order, role_key) \
         VALUES ($1, $2::uuid, 1, 'hr')",
    )
    .bind(w.org)
    .bind(&pending)
    .execute(&w.pool)
    .await
    .unwrap();

    let (all, ids) = home(&reader, "all").await;
    assert_eq!(ids, set([&inside[0], &inside[1], &own]), "{all}");
    let (scheduled, ids) = home(&reader, "scheduled").await;
    assert_eq!(ids, set([&inside[0]]), "{scheduled}");
    assert_eq!(
        scheduled["total"], 1,
        "the count holds no outside change: {scheduled}"
    );
    for page in [&all, &scheduled] {
        let text = page.to_string();
        for secret in [
            "Outside scheduled",
            "Outside due",
            "Outside pending",
            pending.as_str(),
            outside[0].as_str(),
            outside[1].as_str(),
        ] {
            assert!(!text.contains(secret), "{secret}: {page}");
        }
        for row in org_rows(page) {
            let drafter = &row["context"]["drafter"];
            if row["id"] == format!("org_change:{own}") {
                assert_ne!(drafter, "", "the holder drafted it: {row}");
            } else {
                assert_eq!(drafter, "", "ops drafted it: {row}");
            }
        }
    }

    // A tenant-wide grant and the ops account meet every approved change and its drafter.
    let tenant = w.holder("TENANT", None).await;
    for ctx in [&w.ops, &tenant] {
        let (all, mut ids) = home(ctx, "all").await;
        // Ops drafted the pending change, so it waits on Ops's Home.
        ids.remove(&pending);
        assert_eq!(
            ids,
            set([&inside[0], &inside[1], &outside[0], &outside[1]]),
            "{all}"
        );
        assert!(
            org_rows(&all).all(|row| row["context"]["drafter"] != ""),
            "{all}"
        );
        let (scheduled, _) = home(ctx, "scheduled").await;
        assert_eq!(scheduled["total"], 2, "{scheduled}");
    }

    // A department grant does not reach the org-change floor on this release, so Home
    // shows it nothing outside its department.
    let x = w.dept_x.clone();
    let department = w.holder("DEPARTMENT", Some(&x)).await;
    let (page, ids) = home(&department, "all").await;
    assert!(ids.is_subset(&set([&inside[0]])), "{page}");
}

/// One door's answer without its per-request correlation fields.
async fn door(ctx: &Ctx, method: &str, id: &str, tail: &str) -> Value {
    let uri = format!("/api/v1/org-changes/{id}{tail}");
    let (status, answer) = ctx.call(method, &uri, None).await;
    json!([status.as_u16(), world::opaque(answer)])
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_workplace_org_holder_cannot_list_read_or_apply_another_workplaces_change(pool: PgPool) {
    let Seeded {
        w,
        reader,
        inside,
        outside,
        own,
    } = seeded(pool).await;
    let (status, list) = reader.call("GET", "/api/v1/org-changes", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let listed: BTreeSet<String> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect();
    let read = door(&reader, "GET", &outside[1], "").await;
    let applied = door(&reader, "POST", &outside[1], "/effectuate").await;
    let status: String =
        sqlx::query_scalar("SELECT status FROM org_change_requests WHERE id = $1::uuid")
            .bind(&outside[1])
            .fetch_one(&w.pool)
            .await
            .unwrap();

    // Each door answers for the outside change as for one that does not exist.
    let random = Uuid::new_v4().to_string();
    let missing = door(&reader, "GET", &random, "").await;
    assert_eq!(missing[0], 404, "{missing}");
    assert_eq!(
        json!({ "list": [listed, list["total"]], "read": read, "apply": applied, "status": status }),
        json!({
            "list": [set([&inside[0], &inside[1], &own]), 3],
            "read": missing,
            "apply": door(&reader, "POST", &random, "/effectuate").await,
            "status": "APPROVED",
        })
    );
}

/// Holds the runtime role's reads of org-change requests at an advisory lock the test
/// takes, so a request can change between a read's scope check and the rows it returns.
async fn hold_request_reads(pool: &PgPool) {
    for sql in [
        "CREATE FUNCTION hold_read() RETURNS boolean LANGUAGE plpgsql VOLATILE \
         AS 'BEGIN PERFORM pg_advisory_xact_lock_shared(4242); RETURN true; END'",
        "CREATE POLICY hold_reads ON org_change_requests AS RESTRICTIVE FOR SELECT \
         TO console_rt USING (hold_read())",
    ] {
        sqlx::query(sql).execute(pool).await.unwrap();
    }
}

/// `ctx`'s answer at `uri` when request `id` is moved to unit `outside` while the read
/// waits after its first look at the requests.
async fn raced(w: &World, ctx: &Ctx, uri: &str, id: &str, outside: &str) -> (StatusCode, Value) {
    let mut gate = w.pool.acquire().await.unwrap();
    let lock = "SELECT pg_advisory_lock(4242)";
    sqlx::query(lock).execute(&mut *gate).await.unwrap();
    let change = async {
        let waiting = "SELECT count(*) FROM pg_locks WHERE locktype = 'advisory' \
            AND objid = 4242 AND NOT granted \
            AND database = (SELECT oid FROM pg_database WHERE datname = current_database())";
        let mut polls = 0;
        while sqlx::query_scalar::<_, i64>(waiting)
            .fetch_one(&w.pool)
            .await
            .unwrap()
            == 0
        {
            polls += 1;
            assert!(polls < 500, "the read never reached the requests");
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        sqlx::query(
            "UPDATE org_change_requests SET target_ref = $2, proposal = jsonb_build_array( \
             jsonb_build_object('op', 'RENAME_ORG_UNIT', 'orgUnitId', $2, 'name', 'Moved')) \
             WHERE id = $1::uuid",
        )
        .bind(id)
        .bind(outside)
        .execute(&w.pool)
        .await
        .unwrap();
        let unlock = "SELECT pg_advisory_unlock(4242)";
        sqlx::query(unlock).execute(&mut *gate).await.unwrap();
    };
    tokio::join!(ctx.call("GET", uri, None), change).0
}

/// A scoped read answers with the request it judged: one moved beyond the grant between
/// the scope check and the data comes back as it was when judged, in detail and in the list.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_scoped_read_returns_the_request_it_judged(pool: PgPool) {
    let mut w = world::world_with_lines(pool, org_lines()).await;
    let (x, b) = (w.dept_x.clone(), w.dept_b.clone());
    let first = approved(&w, &x, "Inside due", 0).await;
    let wp_a = w.wp_a.clone();
    let reader = w.holder("WORKPLACE", Some(&wp_a)).await;
    hold_request_reads(&w.pool).await;

    let uri = format!("/api/v1/org-changes/{first}");
    let (status, detail) = raced(&w, &reader, &uri, &first, &b).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["target"]["ref"], x.as_str(), "{detail}");

    let second = approved(&w, &x, "Inside later", 0).await;
    let (status, list) = raced(&w, &reader, "/api/v1/org-changes", &second, &b).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let targets: Vec<&Value> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| &item["target"]["ref"])
        .collect();
    assert_eq!(targets, [&json!(x)], "{list}");
}
