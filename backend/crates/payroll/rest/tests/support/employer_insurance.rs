// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_platform_test_support::overlap::overlap;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn employer_premiums_bind_the_establishment_month_and_preserve_employee_net(pool: PgPool) {
    let keys = Keys::generate();
    let rt = runtime_role_pool(&pool).await;
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let actor = seed_user(&pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(&pool, org, actor, None).await;
    let token = keys.token(&pool, actor, org, "EXECUTIVE").await;
    let employee = seed_employee(&pool, org, "Alice").await;
    let entity: Uuid = sqlx::query_scalar("INSERT INTO legal_entities (org_id,id,biz_kind,created_change_mode) VALUES ($1,gen_random_uuid(),'CORPORATION','MIGRATION') RETURNING id")
        .bind(org.as_uuid()).fetch_one(&pool).await.unwrap();
    let workplace: Uuid = sqlx::query_scalar("INSERT INTO workplaces (org_id,id,legal_entity_id,needs_confirmation,created_change_mode) VALUES ($1,gen_random_uuid(),$2,true,'MIGRATION') RETURNING id")
        .bind(org.as_uuid()).bind(entity).fetch_one(&pool).await.unwrap();
    let run = seed_run(&pool, org, actor).await;
    sqlx::query("INSERT INTO payroll_draft_lines (org_id,run_id,employee_id,employee_source_key,employee_display_name,employee_company,attendance_event_count,legal_entity_id,workplace_id)
        VALUES ($1,$2,$3,'emp-a','Alice','SAE',1,$4,$5)")
        .bind(org.as_uuid()).bind(run).bind(employee).bind(entity).bind(workplace).execute(&pool).await.unwrap();
    seed_period_lock(&pool, org).await;
    let close = format!("/api/v1/payroll/runs/{run}/close-attendance");
    let path = format!("/api/v1/payroll/runs/{run}/wage-sources");
    let (status, detail) = send(
        &rt,
        &keys,
        "POST",
        &close,
        &token,
        Some(json!({"attest":true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let post = |row: Value| {
        send(
            &rt,
            &keys,
            "POST",
            &path,
            &token,
            Some(json!({"wage_sources":[row]})),
        )
    };
    let mut row = json!({"employee_id":employee,"expected_revision":0,"source_ref":"JUNE-PAY",
        "payroll":{"monthly_gross_pay_won":3000000,"nts_tax_row":{"table_version":"reviewed","monthly_income_tax_won":74350,"local_income_tax_won":7430}}});
    let (status, detail) = post(row.clone()).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let net = detail["lines"][0]["net_won"].as_i64().unwrap();
    assert!(detail["lines"][0]["employer_contributions"].is_null());
    // The import fixture has no employment assignments for the roster refresh.
    // Supply the verified historical placement used by this employer assessment.
    sqlx::query("UPDATE payroll_draft_lines SET legal_entity_id=$2, workplace_id=$3 WHERE run_id=$1 AND employee_id=$4")
        .bind(run).bind(entity).bind(workplace).bind(employee).execute(&pool).await.unwrap();
    let month: String = sqlx::query_scalar(
        "SELECT to_char(period_end,'YYYY-MM') FROM payroll_draft_runs WHERE id=$1",
    )
    .bind(run)
    .fetch_one(&pool)
    .await
    .unwrap();
    row["expected_revision"] = json!(1);
    row["payroll"]["employer_insurance"] = json!({
        "legal_entity_id":entity,"workplace_id":workplace,"assessment_month":month,"evidence_ref":"AGENCY-2026-JUNE",
        "employment_stabilization":{"method":"PUBLISHED","assessment_base_won":2000000,"employer_class":"BELOW150"},
        "workers_compensation":{"method":"INDIVIDUAL","assessment_base_won":3000000,"industry_code":"907","commuting_covered":true,"assigned_industry_rate_ppm":4800}
    });
    let mut bad = row.clone();
    bad["payroll"]["employer_insurance"]["workplace_id"] = json!(Uuid::new_v4());
    assert_eq!(post(bad).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    let mut bad = row.clone();
    bad["payroll"]["employer_insurance"]["assessment_month"] = json!("2025-12");
    assert_eq!(post(bad).await.0, StatusCode::UNPROCESSABLE_ENTITY);
    for _ in 0..2 {
        let (status, detail) = post(row.clone()).await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        let line = &detail["lines"][0];
        let p = &line["employer_contributions"];
        assert_eq!(line["net_won"], net);
        assert_eq!(line["wage_source_revision"], 2);
        assert_eq!(p["workers_compensation"]["amount_won"], 16200);
        assert_eq!(p["employment_stabilization"]["amount_won"], 5000);
        assert_eq!(p["evidence_ref"], "AGENCY-2026-JUNE");
    }
    row["expected_revision"] = json!(2);
    row["payroll"]["employer_insurance"]["workers_compensation"] =
        json!({"method":"AGENCY_AMOUNT","assessed_amount_won":16070});
    let (status, detail) = post(row.clone()).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["lines"][0]["net_won"], net);
    assert_eq!(
        detail["lines"][0]["employer_contributions"]["workers_compensation"]["amount_won"],
        16070
    );
    assert!(sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM payroll_line_calculations WHERE run_id=$1 AND employer_contributions->'workers_compensation'->>'amount_won'='16200')")
        .bind(run).fetch_one(&pool).await.unwrap());
    // An additional off-cycle run must not book the same employee/establishment month twice.
    let other = seed_run(&pool, org, actor).await;
    assert_ne!(other, run);
    sqlx::query("UPDATE payroll_draft_runs SET status='ATTENDANCE_CLOSED' WHERE id=$1")
        .bind(other)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO payroll_draft_lines (org_id,run_id,employee_id,employee_source_key,employee_display_name,employee_company,attendance_event_count,legal_entity_id,workplace_id)
        VALUES ($1,$2,$3,'emp-a','Alice','SAE',1,$4,$5)")
        .bind(org.as_uuid()).bind(other).bind(employee).bind(entity).bind(workplace).execute(&pool).await.unwrap();
    let mut duplicate = row.clone();
    duplicate["expected_revision"] = json!(0);
    let (status, _) = send(
        &rt,
        &keys,
        "POST",
        &format!("/api/v1/payroll/runs/{other}/wage-sources"),
        &token,
        Some(json!({"wage_sources":[duplicate]})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM payroll_wage_sources WHERE run_id=$1")
            .bind(other)
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
    sqlx::query(
        "UPDATE payroll_draft_lines SET workplace_id=NULL WHERE run_id=$1 AND employee_id=$2",
    )
    .bind(run)
    .bind(employee)
    .execute(&pool)
    .await
    .unwrap();
    let (status, refreshed) = send(
        &rt,
        &keys,
        "POST",
        &format!("/api/v1/payroll/runs/{run}/calculate"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{refreshed}");
    let refreshed = &refreshed["lines"][0];
    assert_eq!(refreshed["net_won"], net);
    assert_eq!(
        refreshed["employer_contributions"]["requires_placement_review"],
        true
    );
    assert!(refreshed["employer_contributions"]["workers_compensation"].is_null());
    row["expected_revision"] = json!(3);
    row["payroll"]
        .as_object_mut()
        .unwrap()
        .remove("employer_insurance");
    assert_eq!(post(row).await.0, StatusCode::UNPROCESSABLE_ENTITY);
}

/// Two runs that claim the same people's month at the same moment, their lines stored in opposite
/// order and read as stored: one is kept, and the other is told that it is.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn two_uploads_that_hold_each_others_people_end_in_one_refusal(pool: PgPool) {
    sqlx::raw_sql("DO $$ BEGIN EXECUTE format('ALTER DATABASE %I SET enable_indexscan = off', current_database());
        EXECUTE format('ALTER DATABASE %I SET enable_bitmapscan = off', current_database()); END $$")
        .execute(&pool).await.unwrap();
    let (keys, rt) = (Keys::generate(), runtime_role_pool(&pool).await);
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let actor = seed_user(&pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(&pool, org, actor, None).await;
    let token = keys.token(&pool, actor, org, "EXECUTIVE").await;
    let people = [
        seed_employee(&pool, org, "Alice").await,
        seed_employee(&pool, org, "Bob").await,
    ];
    let place = Uuid::new_v4();
    sqlx::query("WITH entity AS (INSERT INTO legal_entities (org_id,id,biz_kind,created_change_mode) VALUES ($1,$2,'CORPORATION','MIGRATION'))
        INSERT INTO workplaces (org_id,id,legal_entity_id,needs_confirmation,created_change_mode) VALUES ($1,$2,$2,true,'MIGRATION')")
        .bind(org.as_uuid()).bind(place).execute(&pool).await.unwrap();
    seed_period_lock(&pool, org).await;
    let mut runs = Vec::new();
    for order in [[0, 1], [1, 0]] {
        let run = seed_run(&pool, org, actor).await;
        for person in order {
            sqlx::query("INSERT INTO payroll_draft_lines (org_id,run_id,employee_id,employee_source_key,employee_display_name,employee_company,attendance_event_count,legal_entity_id,workplace_id)
                VALUES ($1,$2,$3,$3::text,'Person','SAE',1,$4,$4)")
                .bind(org.as_uuid()).bind(run).bind(people[person]).bind(place).execute(&pool).await.unwrap();
        }
        sqlx::query("UPDATE payroll_draft_runs SET status='ATTENDANCE_CLOSED' WHERE id=$1")
            .bind(run)
            .execute(&pool)
            .await
            .unwrap();
        runs.push(run);
    }
    let month: String = sqlx::query_scalar(
        "SELECT to_char(period_end,'YYYY-MM') FROM payroll_draft_runs WHERE id=$1",
    )
    .bind(runs[0])
    .fetch_one(&pool)
    .await
    .unwrap();
    let rows = people.map(|person| json!({"employee_id":person,"expected_revision":0,"source_ref":"JUNE-PAY",
        "payroll":{"monthly_gross_pay_won":3000000,
            "nts_tax_row":{"table_version":"reviewed","monthly_income_tax_won":74350,"local_income_tax_won":7430},
            "employer_insurance":{"legal_entity_id":place,"workplace_id":place,"assessment_month":month,"evidence_ref":"AGENCY",
                "employment_stabilization":{"method":"PUBLISHED","assessment_base_won":2000000,"employer_class":"BELOW150"}}}}));
    let paths = [0, 1].map(|n| format!("/api/v1/payroll/runs/{}/wage-sources", runs[n]));
    let [first, second] = [0, 1].map(|n| {
        let body = Some(json!({ "wage_sources": rows }));
        send(&rt, &keys, "POST", &paths[n], &token, body)
    });
    // The first upload stops between its two people until the second waits for it.
    let mut held = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM payroll_draft_lines WHERE run_id=$1 AND employee_id=$2 FOR UPDATE")
        .bind(runs[0])
        .bind(people[1])
        .execute(held.as_mut())
        .await
        .unwrap();
    let beside = overlap(&pool, held, first, second).await;
    assert!(beside.overlapped, "the first upload did not wait");
    let mut answers = [beside.first, beside.second];
    answers.sort_by_key(|answer| answer.0);
    assert_eq!(answers[0].0, StatusCode::OK, "{}", answers[0].1);
    assert_eq!(answers[1].0, StatusCode::CONFLICT, "{}", answers[1].1);
    // In one order the second only waits, and this would say nothing about a deadlock.
    let mut met = 0_i64;
    for _ in 0..60 {
        met = sqlx::query_scalar(
            "SELECT deadlocks FROM pg_stat_database WHERE datname = current_database()",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        if met > 0 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    assert_eq!(met, 1, "the uploads claimed their people in one order");
}
