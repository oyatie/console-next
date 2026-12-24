// SPDX-License-Identifier: LicenseRef-Proprietary
//! An attendance row whose employee number and name belong to different people is held in the
//! preview, in the dry run and on applying, and nothing is booked on either of them.
use super::*;

const HEADING: &str =
    "employee_number,employee_name,branch_name,work_date,check_in,check_out,minutes_worked";

async fn step(
    service: &axum::Router,
    bearer: &str,
    run: &str,
    step: &str,
    body: Value,
) -> (StatusCode, Value) {
    let path = format!("/api/v1/hr/attendance-import/{run}/{step}");
    send(service, "POST", &path, Some(bearer), Some(body)).await
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_row_that_names_two_people_is_held(pool: PgPool) {
    let (org, actor) = seed_tenant_admin(&pool, "att-identity").await;
    attendance_grants::grant(&pool, org, actor, None).await;
    let keys = keys();
    let bearer = token(&pool, &keys, *org.as_uuid(), actor, "SUPER_ADMIN").await;
    let service = build_router(app_state(runtime_pool(&pool).await, keys.1.clone()).unwrap());
    let org = *org.as_uuid();
    setup_branch(&pool, org, "HQ").await;
    let renee = seed_emp(&pool, org, Some("K001"), "Ren\u{e9} Han", "k1").await;
    let yoo = seed_emp(&pool, org, Some("K002"), "Yoo Jin", "k2").await;
    let day = "HQ,2026-08-02,09:00,18:00,540";
    let mixed = format!("K002,Ren\u{e9} Han,{day}");
    let booked = || {
        sqlx::query_as::<_, (Uuid, i32)>(
            "SELECT employee_id, source_row FROM attendance_direct_import_events ORDER BY source_row",
        )
        .fetch_all(&pool)
    };

    // The number is somebody else's; the second row spells the name as the roster import accepts it.
    let csv = format!("{HEADING}\n{mixed}\nK001,RENe\u{301}  han,{day}\n");
    let (_, preview) = upload_csv(&service, &bearer, &csv).await;
    let run = preview["run_id"].as_str().unwrap();
    let agreed = json!({"checklist_all_acknowledged": true});
    let (_, dry) = step(&service, &bearer, run, "dry-run", json!({})).await;
    let (_, applied) = step(&service, &bearer, run, "apply", agreed.clone()).await;
    let names = format!("K001 {renee}, K002 {yoo}: {applied}");
    assert_eq!(booked().await.unwrap(), [(renee, 3)], "{names}");

    let shown = &preview["sample_rows"][0];
    assert_eq!(shown["row_status"], "ERROR", "{preview}");
    let codes = &shown["validation"]["errors"];
    assert_eq!(codes, &json!(["employee_name_mismatch"]));
    assert_eq!(preview["candidate_rows"], 1, "{preview}");
    let checked = (&dry["ready_rows"], &dry["error_rows"]);
    assert_eq!(checked, (&json!(1), &json!(1)), "{dry}");
    for held in [&dry["row_errors"][0], &applied["skipped_rows"][0]] {
        assert_eq!(held["source_row"], 2);
        assert_eq!(held["code"], "employee_name_mismatch");
        assert_eq!(held["employee_number"], "K002");
        assert_eq!(held["employee_name"], "Ren\u{e9} Han");
        let found = json!({"name": "Yoo Jin", "employee_number": "K002"});
        assert_eq!(held["person"], found);
    }
    // A run's stored answers are read by more people than may record attendance.
    let stored: String =
        sqlx::query_scalar("SELECT concat(dry_run_summary, apply_summary) FROM data_import_runs")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(stored.contains("employee_name_mismatch"), "{stored}");
    for personal in ["K002", "Han", "Yoo"] {
        assert!(!stored.contains(personal), "{personal}: {stored}");
    }

    // A run checked before names were compared is compared when it is applied.
    let (_, preview) = upload_csv(&service, &bearer, &format!("{HEADING}\n{mixed}\n")).await;
    let run = preview["run_id"].as_str().unwrap();
    sqlx::query("UPDATE data_import_runs SET status = 'DRY_RUN' WHERE id = $1::uuid")
        .bind(run)
        .execute(&pool)
        .await
        .unwrap();
    let (status, refused) = step(&service, &bearer, run, "apply", agreed).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert!(
        booked()
            .await
            .unwrap()
            .iter()
            .all(|(person, _)| *person != yoo)
    );
}
