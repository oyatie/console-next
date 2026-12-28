// SPDX-License-Identifier: LicenseRef-Proprietary
//! The roster facts through the correction path (the first hire date's bound is the
//! domain's `validate_first_hire`, tested there): each refusal names its code and
//! writes nothing; the values read back with one ledger row each; a destroyed void
//! record keeps none of them.
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn roster_fact_refusals_name_their_code_and_write_nothing(pool: PgPool) {
    let w = world(&pool).await;
    for (changes, code) in [
        (
            json!({"residence_status": "E-9"}),
            "residence_status_nationality_required",
        ),
        (
            json!({"nationality": "KR", "residence_status": "E-9"}),
            "residence_status_not_applicable",
        ),
        (
            json!({"nationality": "VN", "residence_status": "Z-9"}),
            "residence_status_unknown",
        ),
    ] {
        let err = correct_on(&pool, &w, w.in_a, changes.clone())
            .await
            .unwrap_err();
        assert_eq!(
            (err.status, err.code),
            (StatusCode::UNPROCESSABLE_ENTITY, code),
            "{changes}"
        );
    }
    assert!(ledger(&pool, w.in_a).await.is_empty());
    let facts = w.hr.personal_facts(w.hr(w.hr_one), w.in_a).await.unwrap();
    assert_eq!((facts.nationality, facts.residence_status), (None, None));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn roster_facts_read_back_with_a_ledger_row_each_and_go_with_a_destroyed_record(
    pool: PgPool,
) {
    let w = world(&pool).await;
    correct_on(
        &pool,
        &w,
        w.in_a,
        json!({
            "nationality": "VN", "residence_status": "E-7-1", "residence_end_date": "2027-02-20", "first_hire_date": "2001-03-02",
            "leave_base_date": "2024-01-01", "leave_settlement_basis": "fiscal_year",
            "work_arrangement": "ROTATION", "qualifications": ["Electrician", " Electrician", "Welder"],
            "severance_interim_date": "2023-12-31", "personal_email": "Avery@Example.com",
            "address": {"source": "MANUAL_UNVERIFIED", "road_addr_part1": "Seoul Gangnam-gu Teheran-ro 1",
                        "si_nm": "Seoul", "sgg_nm": "Gangnam-gu"},
            "emergency_contacts": [{"name": "Kim Contact", "relation": "SIBLING", "phone": "010-2000-3000", "contact_notified": true}],
        }),
    )
    .await
    .unwrap();
    let facts = w.hr.personal_facts(w.hr(w.hr_one), w.in_a).await.unwrap();
    assert_eq!(facts.residence_status.as_deref(), Some("E-7"));
    assert!(facts.residence_statuses.iter().any(|s| s.code == "E-9"));
    assert_eq!(facts.residence_end_date.as_deref(), Some("2027-02-20"));
    assert_eq!(facts.first_hire_date.as_deref(), Some("2001-03-02"));
    assert_eq!(facts.leave_settlement_basis.as_deref(), Some("FISCAL_YEAR"));
    assert_eq!(facts.work_arrangement.as_deref(), Some("ROTATION"));
    assert_eq!(
        facts.qualifications,
        Some(vec!["Electrician".to_owned(), "Welder".to_owned()])
    );
    let rows = ledger(&pool, w.in_a).await;
    assert_eq!(rows.len(), 12);
    let listed = rows
        .iter()
        .find(|(field, _, _)| field == "qualifications")
        .unwrap();
    assert_eq!(
        listed.2,
        json!(["Electrician", "Welder"]),
        "the ledger holds the list as JSON"
    );

    // The bulk grid's batch read gives the same current values.
    let batch =
        w.hr.query_register_facts(
            w.hr(w.hr_one),
            serde_json::from_value(json!({"ids": [w.in_a]})).unwrap(),
        )
        .await
        .unwrap();
    let item = serde_json::to_value(&batch.items[0]).unwrap();
    assert_eq!(
        (
            &item["nationality"],
            &item["residence_status"],
            &item["work_arrangement"]
        ),
        (&json!("VN"), &json!("E-7"), &json!("ROTATION"))
    );
    assert_eq!(item["qualifications"], json!(["Electrician", "Welder"]));
    assert_eq!(item["residence_end_date"], "2027-02-20");
    assert_eq!(item["severance_interim_date"], "2023-12-31");

    // A nationality that would leave the recorded status without a foreign one is refused.
    let err = correct_on(&pool, &w, w.in_a, json!({"nationality": "KR"}))
        .await
        .unwrap_err();
    assert_eq!(err.code, "residence_status_not_applicable");

    // Clearing the list is one more ledger row; the record says not entered.
    correct_on(&pool, &w, w.in_a, json!({"qualifications": []}))
        .await
        .unwrap();
    let facts = w.hr.personal_facts(w.hr(w.hr_one), w.in_a).await.unwrap();
    assert_eq!(facts.qualifications, None);

    // The void tombstone's destruction takes the personal facts with the rest: the record
    // marked void (its shape only), then the production tombstone function.
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1::text, true), set_config('app.include_voided', 'on', true)")
        .bind(w.org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "UPDATE employees SET employment_status = 'VOIDED', voided_at = now(), void_mode = 'SETUP', \
         void_reason_code = 'DUPLICATE_ENTRY', voided_by = (SELECT id FROM users WHERE org_id = $1 LIMIT 1) \
         WHERE org_id = $1 AND id = $2",
    )
    .bind(w.org)
    .bind(w.in_a)
    .execute(tx.as_mut())
    .await
    .unwrap();
    sqlx::query("SELECT employee_void_destroy_pii($1, false)")
        .bind(w.in_a)
        .execute(tx.as_mut())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let left: Option<Value> = sqlx::query_scalar(
        "SELECT jsonb_strip_nulls(to_jsonb(f) - '{org_id,employee_id,updated_at,bank_account_registered}'::text[]) \
         FROM employee_personal_facts f WHERE org_id = $1 AND employee_id = $2",
    )
    .bind(w.org)
    .bind(w.in_a)
    .fetch_optional(&pool)
    .await
    .unwrap();
    assert_eq!(
        left,
        Some(json!({})),
        "no personal fact outlives the destruction"
    );
    let addresses: i64 =
        sqlx::query_scalar("SELECT count(*) FROM employee_addresses WHERE employee_id = $1")
            .bind(w.in_a)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(addresses, 0, "the home address goes with the rest");
    let contacts: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM employee_emergency_contacts WHERE employee_id = $1",
    )
    .bind(w.in_a)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(contacts, 0, "a third person's contact goes with the record");
}

/// The running program may write the end of a stay, and only its own company's.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_end_of_a_stay_is_out_of_reach_for_another_company(pool: PgPool) {
    let w = world(&pool).await;
    let stay =
        json!({"nationality": "VN", "residence_status": "E-9", "residence_end_date": "2027-02-20"});
    correct_on(&pool, &w, w.in_a, stay).await.unwrap();
    let runtime = console_platform_test_support::runtime_role_pool(&pool).await;
    for (company, reached) in [(Uuid::new_v4(), 0), (w.org, 1)] {
        let mut tx = runtime.begin().await.unwrap();
        sqlx::query("SELECT set_config('app.current_org', $1::text, true)")
            .bind(company.to_string())
            .execute(tx.as_mut())
            .await
            .unwrap();
        let written =
            sqlx::query("UPDATE employee_personal_facts SET residence_end_date = '2030-01-01'")
                .execute(tx.as_mut())
                .await
                .unwrap();
        assert_eq!(written.rows_affected(), reached, "{company}");
    }
}
