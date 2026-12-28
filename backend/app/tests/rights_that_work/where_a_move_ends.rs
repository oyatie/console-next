// SPDX-License-Identifier: LicenseRef-Proprietary
//! Legal entities and workplaces are changed inside the right that was given, whatever else the holder may read, and
//! a department or a person is moved only to a place the holder's own right names too.
use super::where_a_unit_lies::{REFUSED, code_of, in_setup, places};
use super::*;
use std::time::Duration;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_workplace_is_changed_by_its_own_right_whatever_else_is_read(pool: PgPool) {
    let p = places(pool).await;
    let w = &p.w;
    let code = |site: &str| format!("/api/v1/workplaces/{site}/code");
    for read in [None, Some("hr_basic:view"), Some("org:view")] {
        let at_workplace = p.holder("WORKPLACE", &w.wp_a, read).await;
        let at_entity = p.holder("LEGAL_ENTITY", &w.le_a, read).await;
        for (who, site, inside) in [
            (&at_workplace, &w.wp_a, true),
            (&at_workplace, &p.sibling, false),
            (&at_entity, &p.sibling, true),
            (&at_entity, &p.site_b, false),
        ] {
            let version: i32 = sqlx::query_scalar(
                "SELECT max(version) FROM workplace_revisions WHERE workplace_id = $1::uuid",
            )
            .bind(site)
            .fetch_one(&w.pool)
            .await
            .unwrap();
            let new = Uuid::new_v4().simple().to_string()[..8].to_owned();
            let body = json!({ "expected_version": version, "code": new });
            let answer = who.call("PUT", &code(site), Some(body)).await;
            if inside {
                assert_eq!(answer.0, StatusCode::OK, "{read:?}: {answer:?}");
            } else {
                assert_eq!(code_of(&answer), REFUSED, "{read:?}: {answer:?}");
            }
        }
        // A list of the whole company takes the right over all of it.
        let kind = json!({ "name": "Depot" });
        let answer = at_entity
            .call("POST", "/api/v1/workplace-kinds", Some(kind))
            .await;
        let tenant = (StatusCode::FORBIDDEN, "scope_tenant_wide_only");
        assert_eq!(code_of(&answer), tenant, "{read:?}: {answer:?}");
    }
    let reader = p
        .served
        .holder(w, &["org:view"], "TENANT", &w.org.to_string())
        .await;
    let body = json!({ "expected_version": 1, "code": "W-9" });
    let answer = reader.call("PUT", &code(&w.wp_a), Some(body)).await;
    assert_eq!(
        code_of(&answer),
        (StatusCode::FORBIDDEN, "forbidden"),
        "{answer:?}"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_workplace_closes_only_into_places_its_planner_holds(pool: PgPool) {
    let p = places(pool).await;
    let w = &p.w;
    let uri = format!("/api/v1/workplaces/{}/close-plan", p.sibling);
    let lines = ["org:edit", "hr_basic:edit", "appointment:edit"];
    let at_workplace = p.served.holder(w, &lines, "WORKPLACE", &p.sibling).await;
    let at_entity = p.served.holder(w, &lines, "LEGAL_ENTITY", &w.le_a).await;
    let plan = |units: Value| {
        json!({ "closed_on": "2099-01-01", "units": units,
                "people": [{ "employee_id": p.sibling_person, "action": "TRANSFER", "to_org_unit_id": w.dept_x }] })
    };
    let away =
        |unit: &String| json!({ "org_unit_id": unit, "action": "MOVE", "to_parent_id": w.dept_x });
    let gone = |unit: &String| json!({ "org_unit_id": unit, "action": "DISSOLVE" });
    let moves = plan(p.beside.iter().map(away).collect());
    let transfers = plan(p.beside.iter().map(gone).collect());
    for body in [&moves, &transfers] {
        let answer = at_workplace.call("POST", &uri, Some(body.clone())).await;
        assert_eq!(code_of(&answer), REFUSED, "{answer:?}");
    }
    let jobs: i64 = sqlx::query_scalar("SELECT count(*) FROM workplace_close_jobs")
        .fetch_one(&w.pool)
        .await
        .unwrap();
    assert_eq!(jobs, 0, "a refused plan writes nothing");
    let answer = at_entity.call("POST", &uri, Some(moves)).await;
    assert_eq!(answer.0, StatusCode::OK, "{answer:?}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_corrected_transfer_stays_inside_the_right_it_was_recorded_with(pool: PgPool) {
    let p = places(pool).await;
    let w = &p.w;
    let lines = ["hr_basic:edit", "appointment:edit"];
    let who = p.served.holder(w, &lines, "WORKPLACE", &w.wp_a).await;
    let events = format!("/api/v1/employees/{}/lifecycle-events", w.a1);
    let transfer = |unit: &str| {
        json!({ "event_type": "TRANSFER", "effective_date": support::today_kst(), "to_org_unit_id": unit,
                "comment": "Moves to the new team" })
    };
    let (status, moved) = who.call("POST", &events, Some(transfer(&w.dept_y))).await;
    assert!(status.is_success(), "{status}: {moved}");
    let mut event = moved["id"].as_str().unwrap().to_owned();
    for (unit, inside) in [
        (&p.elsewhere[0], false),
        (&p.beside[0], false),
        (&p.here[1], true),
    ] {
        let uri = format!("{events}/{event}/correct");
        let body = json!({ "replacement": transfer(unit), "reason_code": "INPUT_ERROR" });
        let answer = who.call("POST", &uri, Some(body)).await;
        if inside {
            assert!(answer.0.is_success(), "{answer:?}");
            event = answer.1["id"].as_str().unwrap().to_owned();
        } else {
            assert_eq!(code_of(&answer), REFUSED, "{answer:?}");
        }
    }
    let now: String =
        sqlx::query_scalar("SELECT org_unit_id::text FROM employees WHERE id = $1::uuid")
            .bind(&w.a1)
            .fetch_one(&w.pool)
            .await
            .unwrap();
    assert_eq!(now, p.here[1]);
    assert_ne!(event, moved["id"]);
}

/// How many requests wait for a department's lock.
async fn waiting(pool: &PgPool) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM pg_locks WHERE locktype = 'advisory' AND NOT granted \
           AND database = (SELECT oid FROM pg_database WHERE datname = current_database())",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_moved_in_between_counts_where_it_is_then(pool: PgPool) {
    let p = in_setup(pool).await;
    let w = &p.w;
    let here = p.holder("WORKPLACE", &w.wp_a, None).await;
    let there = p.holder("WORKPLACE", &p.sibling, None).await;
    let moved = &p.here[1];
    assert_eq!(p.put_code(&here, moved, "M-1").await.0, StatusCode::OK);
    assert_eq!(code_of(&p.put_code(&there, moved, "M-2").await), REFUSED);
    // The move is first in the line for the department, the change second: both wait, then run in that order.
    let mut gate = w.pool.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('org_unit:' || $1, 0))")
        .bind(moved)
        .execute(&mut *gate)
        .await
        .unwrap();
    let op = json!({ "op": "MOVE", "org_unit_id": moved, "expected_version": p.version(moved).await,
                     "workplace_id": p.sibling });
    let one_more_waits = async |n: i64| {
        for _ in 0..200 {
            if waiting(&w.pool).await >= n {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("nobody waits for the department");
    };
    let (move_it, late, ()) = tokio::join!(
        p.ops.call(
            "POST",
            "/api/v1/org-structure/batches",
            Some(json!({ "ops": [op] }))
        ),
        async {
            one_more_waits(1).await;
            p.put_code(&here, moved, "M-3").await
        },
        async {
            one_more_waits(2).await;
            gate.commit().await.unwrap();
        },
    );
    assert_eq!(move_it.0, StatusCode::CREATED, "{move_it:?}");
    assert_eq!(code_of(&late), REFUSED, "{late:?}");
    let answer = p.put_code(&there, moved, "M-4").await;
    assert_eq!(answer.0, StatusCode::OK, "{answer:?}");
}
