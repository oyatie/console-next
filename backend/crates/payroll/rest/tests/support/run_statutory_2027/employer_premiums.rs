// SPDX-License-Identifier: LicenseRef-Proprietary
//! Employer premiums on a 2027 run, and the refusal for a year the employer schedule does not cover.
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_2027_run_takes_employer_premiums_and_an_uncovered_year_is_refused_by_code(pool: PgPool) {
    let keys = Keys::generate();
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let actor = seed_user(&pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(&pool, org, actor, None).await;
    let token = keys.token(&pool, actor, org, "EXECUTIVE").await;
    let january = (date!(2027 - 01 - 01), date!(2027 - 01 - 31));
    let group = (first_of_month(0), january.0);
    let paid = calculate(
        &pool,
        &keys,
        &token,
        org,
        group,
        january,
        date!(2027 - 01 - 25),
    )
    .await;
    assert_eq!(paid.status, StatusCode::OK, "{}", paid.detail);
    // rls-arming: ok owner seeds the workplace the employer assessment binds and places the line there.
    let (entity, workplace): (Uuid, Uuid) = sqlx::query_as("INSERT INTO workplaces (org_id,id,legal_entity_id,needs_confirmation,created_change_mode) SELECT r.org_id,gen_random_uuid(),g.legal_entity_id,true,'MIGRATION' FROM payroll_draft_runs r JOIN pay_groups g ON g.id=r.pay_group_id WHERE r.id=$1 RETURNING legal_entity_id,id")
        .bind(paid.run).fetch_one(&pool).await.unwrap();
    sqlx::query(
        "UPDATE payroll_draft_lines SET legal_entity_id=$2, workplace_id=$3 WHERE run_id=$1",
    )
    .bind(paid.run)
    .bind(entity)
    .bind(workplace)
    .execute(&pool)
    .await
    .unwrap();
    let rt = runtime_role_pool(&pool).await;
    let path = format!("/api/v1/payroll/runs/{}/wage-sources", paid.run);
    let row = |revision: i32, month: &str| {
        json!({"employee_id": paid.employee, "expected_revision": revision, "source_ref": "PAY-2027",
        "payroll": {"monthly_gross_pay_won": 3_000_000, "base_pay_won": 3_000_000,
            "resident_monthly_annex": {"withholding_wage_won": 3_000_000, "family_count": 1,
                "children_8_to_20": 0, "election_percent": 100, "secondary_workplace": false,
                "local_discard_sub_ten_won": false},
            "employer_insurance": {"legal_entity_id": entity, "workplace_id": workplace,
                "assessment_month": month, "evidence_ref": "AGENCY-2027",
                "employment_stabilization": {"method": "PUBLISHED",
                    "assessment_base_won": 2_000_000, "employer_class": "BELOW150"}}}})
    };
    let post = |row: Value| {
        send(
            &rt,
            &keys,
            "POST",
            &path,
            &token,
            Some(json!({"wage_sources": [row]})),
        )
    };

    let (status, detail) = post(row(1, "2027-01")).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let premium = &detail["lines"][0]["employer_contributions"]["employment_stabilization"];
    // 2027 carries the 2026 rate forward until its notice is issued, and says so.
    assert_eq!(premium["amount_won"], 5000, "{detail}");
    assert_eq!(premium["provisional"], true, "{detail}");

    // rls-arming: ok owner moves the run into a year the employer schedule does not cover yet.
    sqlx::query("UPDATE payroll_draft_runs SET period_start='2028-01-01',period_end='2028-01-31' WHERE id=$1")
        .bind(paid.run)
        .execute(&pool)
        .await
        .unwrap();
    let (status, detail) = post(row(2, "2028-01")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{detail}");
    assert_eq!(
        detail["error"]["code"], "employer_insurance_year_unsupported",
        "{detail}"
    );
    let revisions: i64 =
        sqlx::query_scalar("SELECT count(*) FROM payroll_wage_sources WHERE run_id=$1")
            .bind(paid.run)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(revisions, 2, "the refused revision writes nothing");
}
