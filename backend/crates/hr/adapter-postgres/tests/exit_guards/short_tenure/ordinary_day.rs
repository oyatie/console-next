// SPDX-License-Identifier: LicenseRef-Proprietary
//! The ordinary daily wage behind the severance floor and notice pay comes from the contract's own schedule.
use super::*;

async fn contract(pool: &PgPool, w: &World, paid_minutes: Option<i32>) -> Uuid {
    correction(pool, w, paid_minutes, None).await
}

/// A contract row, or a correction of one when it supersedes another.
async fn correction(
    pool: &PgPool,
    w: &World,
    paid_minutes: Option<i32>,
    supersedes: Option<Uuid>,
) -> Uuid {
    sqlx::query_scalar("INSERT INTO employee_contracts(org_id,employee_id,created_by,command_id,kind,start_date,wage_won,pay_unit,weekly_minutes,daily_minutes,scheduled_days_per_week,weekly_paid_minutes,supersedes_id) VALUES($1,$2,$3,gen_random_uuid(),'OPEN_ENDED','2024-10-13',3000000,'MONTHLY',1920,480,4,$4,$5) RETURNING id")
        .bind(w.org).bind(w.in_a).bind(w.hr_one).bind(paid_minutes).bind(supersedes).fetch_one(pool).await.unwrap()
}

pub(super) async fn draft(w: &World, id: Uuid) -> Result<Value, HrError> {
    w.hr.draft_exit_approval(
        w.hr(w.hr_one),
        id,
        serde_json::from_value(json!({"submit":false,"settlement_input":wage_input()})).unwrap(),
    )
    .await
    .map(|case| serde_json::to_value(case).unwrap()["settlement_package"].clone())
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_recorded_four_day_schedule_sets_the_daily_wage_and_says_where_it_came_from(
    pool: PgPool,
) {
    let (w, c) = prepared(&pool, "2024-10-13", "2026-10-13").await;
    let id = c["id"].as_str().unwrap().parse().unwrap();
    // No contract schedule: the standard 40-hour week, named as an assumption.
    let p = draft(&w, id).await.unwrap();
    assert_eq!(p["ordinary_daily_wage_won"], 114_832);
    assert_eq!(p["daily_wage_basis"], "STANDARD_WEEK_ASSUMED");
    assert_eq!(
        p["statutory_basis"]["ordinary_daily_wage"],
        json!({"basis":"STANDARD_WEEK_ASSUMED","daily_minutes":480,
               "monthly_standard_hours":{"num":209,"den":1},
               "daily_wage":{"num":"1440000000","den":"12540"}})
    );
    // The employee has already left, so the contract writer refuses the record (a former employee's record
    // changes only by governed correction); the row stands in for one recorded while employed.
    contract(&pool, &w, Some(480)).await;
    let p = draft(&w, id).await.unwrap();
    // 3,000,000 × 8 over the exact 2,400 × 365 / 5,040 = 173.8… hours (never rounded to 174):
    // the ordinary floor (138,082.19… a day) now governs over the 100,000 average.
    assert_eq!(p["ordinary_daily_wage_won"], 138_082);
    assert_eq!(p["statutory_daily_wage_milliwon"], 138_082_191);
    assert_eq!(p["daily_wage_basis"], "CONTRACT");
    let day = json!({"basis":"CONTRACT","daily_minutes":480,
                     "monthly_standard_hours":{"num":876_000,"den":5040},
                     "daily_wage":{"num":"7257600000000","den":"52560000"}});
    assert_eq!(p["statutory_basis"]["ordinary_daily_wage"], day);
    // The filed documents say which working day the daily wage came from, too.
    for document in ["insurance_loss_payload", "approval_payload"] {
        assert_eq!(
            p[document]["ordinary_wage_basis"]["daily_wage"], day,
            "{document}"
        );
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_partial_schedule_or_an_ambiguous_history_refuses_the_settlement_without_writes(
    pool: PgPool,
) {
    let (w, c) = prepared(&pool, "2024-10-13", "2026-10-13").await;
    let id: Uuid = c["id"].as_str().unwrap().parse().unwrap();
    contract(&pool, &w, None).await;
    let package = || {
        sqlx::query_scalar::<_, Value>(
            "SELECT to_jsonb(p) FROM employee_exit_settlement_packages p WHERE exit_case_id=$1",
        )
        .bind(id)
        .fetch_one(&pool)
    };
    let before = package().await.unwrap();
    for code in ["contract_schedule_incomplete", "contract_terms_ambiguous"] {
        let error = draft(&w, id).await.unwrap_err();
        assert_eq!(error.code, code);
        assert_eq!(error.status, http::StatusCode::CONFLICT);
        assert_eq!(package().await.unwrap(), before, "{code}");
        // A second contract over the same dates makes the history ambiguous.
        contract(&pool, &w, Some(480)).await;
    }
}

/// Figures computed before the contract changed are not filed: submitting them is refused by name, with
/// nothing written, until they are computed again from the contract now in force.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_contract_change_between_the_computed_figures_and_submit_refuses_the_submit(
    pool: PgPool,
) {
    let (w, c) = prepared(&pool, "2024-10-13", "2026-10-13").await;
    let id: Uuid = c["id"].as_str().unwrap().parse().unwrap();
    w.hr.apply_due((time::OffsetDateTime::now_utc() + Duration::hours(9)).date())
        .await
        .unwrap();
    let package = || {
        sqlx::query_scalar::<_, Value>(
            "SELECT to_jsonb(p) FROM employee_exit_settlement_packages p WHERE exit_case_id=$1",
        )
        .bind(id)
        .fetch_one(&pool)
    };
    let submit = || {
        w.hr.draft_exit_approval(
            w.hr(w.hr_one),
            id,
            serde_json::from_value(json!({"submit":true})).unwrap(),
        )
    };
    let refused = async |what: &str| {
        let before = package().await.unwrap();
        let error = submit().await.unwrap_err();
        assert_eq!(error.code, "settlement_inputs_changed", "{what}");
        assert_eq!(error.status, http::StatusCode::CONFLICT, "{what}");
        assert_eq!(package().await.unwrap(), before, "{what}");
    };
    // Computed on the assumed standard week, then the working day the note asks for is recorded.
    assert_eq!(
        draft(&w, id).await.unwrap()["daily_wage_basis"],
        "STANDARD_WEEK_ASSUMED"
    );
    let first = contract(&pool, &w, Some(480)).await;
    refused("a first working day").await;
    // Computed again: 3,000,000 × 8 / 173.8….
    assert_eq!(
        draft(&w, id).await.unwrap()["ordinary_daily_wage_won"],
        138_082
    );
    // A correction without the paid weekly hours: 1920 × 365 / 5040 = 139.04… hours.
    correction(&pool, &w, Some(0), Some(first)).await;
    refused("a correction").await;
    assert_eq!(
        draft(&w, id).await.unwrap()["ordinary_daily_wage_won"],
        172_602
    );
    // Nothing changed since: the figures on screen are the ones filed.
    let submitted = submit().await.unwrap();
    assert_eq!(submitted.status, "SUBMITTED");
    let filed = &submitted.settlement_package.unwrap().approval_payload;
    assert_eq!(
        filed["ordinary_wage_basis"]["ordinary_daily_wage_won"],
        172_602
    );
}

/// Figures computed while the exit was scheduled are filed once it applies: applying it changes none of
/// what they were computed from.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn figures_computed_while_the_exit_was_scheduled_are_filed_once_it_applies(pool: PgPool) {
    let exit = (time::OffsetDateTime::now_utc() + Duration::days(30)).date();
    let (w, c) = prepared(&pool, "2024-10-13", &exit.to_string()).await;
    let id: Uuid = c["id"].as_str().unwrap().parse().unwrap();
    contract(&pool, &w, Some(480)).await;
    assert_eq!(draft(&w, id).await.unwrap()["daily_wage_basis"], "CONTRACT");
    w.hr.apply_due(exit.next_day().unwrap()).await.unwrap();
    let submitted =
        w.hr.draft_exit_approval(
            w.hr(w.hr_one),
            id,
            serde_json::from_value(json!({"submit":true})).unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(submitted.status, "SUBMITTED");
}

/// Drops the stored fingerprint, as on a package computed before fingerprints were kept.
async fn without_fingerprint(pool: &PgPool, id: Uuid) {
    sqlx::query("UPDATE employee_exit_settlement_packages SET statutory_basis = statutory_basis - 'inputs_fingerprint' WHERE exit_case_id=$1")
        .bind(id).execute(pool).await.unwrap();
}

/// A not-eligible package keeps no wage figures, so its own save (which sends none) computes it again:
/// one computed before fingerprints were kept is refused on submit once, never for good, and by a reason of
/// its own: nothing is known to have changed.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_not_eligible_package_without_a_fingerprint_is_computed_again_by_its_save(pool: PgPool) {
    let today = (time::OffsetDateTime::now_utc() + Duration::hours(9)).date();
    let (w, c) = prepared(&pool, &today.to_string(), &today.to_string()).await;
    let id: Uuid = c["id"].as_str().unwrap().parse().unwrap();
    w.hr.apply_due(today.next_day().unwrap()).await.unwrap();
    let request = |body: Value| {
        w.hr.draft_exit_approval(w.hr(w.hr_one), id, serde_json::from_value(body).unwrap())
    };
    without_fingerprint(&pool, id).await;
    let error = request(json!({"submit":true})).await.unwrap_err();
    assert_eq!(error.code, "settlement_inputs_unverified");
    assert_eq!(error.status, http::StatusCode::CONFLICT);
    request(json!({"submit":false})).await.unwrap();
    assert_eq!(
        request(json!({"submit":true})).await.unwrap().status,
        "SUBMITTED"
    );
}

/// An eligible package keeps wage figures that a save without them would lose, so a request without them
/// is refused, and saving the figures again computes it anew.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_eligible_package_without_a_fingerprint_is_computed_again_from_its_wage_figures(
    pool: PgPool,
) {
    let (w, c) = prepared(&pool, "2024-10-13", "2026-10-13").await;
    let id: Uuid = c["id"].as_str().unwrap().parse().unwrap();
    w.hr.apply_due((time::OffsetDateTime::now_utc() + Duration::hours(9)).date())
        .await
        .unwrap();
    let request = |body: Value| {
        w.hr.draft_exit_approval(w.hr(w.hr_one), id, serde_json::from_value(body).unwrap())
    };
    draft(&w, id).await.unwrap();
    without_fingerprint(&pool, id).await;
    for body in [json!({"submit":true}), json!({"submit":false})] {
        let error = request(body.clone()).await.unwrap_err();
        assert_eq!(error.code, "settlement_inputs_unverified", "{body}");
    }
    draft(&w, id).await.unwrap();
    assert_eq!(
        request(json!({"submit":true})).await.unwrap().status,
        "SUBMITTED"
    );
}

/// Moves the person's service start, as a governed correction of the hire date does.
pub(super) async fn hired_on(pool: &PgPool, w: &World, date: &str) {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role=replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query("UPDATE employees SET hire_on=$2::text::date, hire_date=$2 WHERE id=$1")
        .bind(w.in_a)
        .bind(date)
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query("UPDATE employment_heads SET hire_date=$2::text::date, service_start_date=$2::text::date, severance_start_date=$2::text::date WHERE employee_id=$1")
        .bind(w.in_a).bind(date).execute(tx.as_mut()).await.unwrap();
    tx.commit().await.unwrap();
}

/// A not-eligible package whose person has since become eligible is computed again by its own save, which
/// sends no wage figures: the package is kept, needing them, and the case is back at the settlement step, so
/// the form asks for them. Submit waits until they are saved.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_not_eligible_package_whose_person_became_eligible_asks_for_wage_figures_on_its_save(
    pool: PgPool,
) {
    let (w, c) = prepared(&pool, "2026-10-13", "2026-10-13").await;
    let id: Uuid = c["id"].as_str().unwrap().parse().unwrap();
    w.hr.apply_due((time::OffsetDateTime::now_utc() + Duration::hours(9)).date())
        .await
        .unwrap();
    let request = |body: Value| {
        w.hr.draft_exit_approval(w.hr(w.hr_one), id, serde_json::from_value(body).unwrap())
    };
    assert_eq!(
        request(json!({"submit":false})).await.unwrap().status,
        "APPROVAL_DRAFTED"
    );
    hired_on(&pool, &w, "2024-10-13").await;
    // The same save answers alike each time.
    for _ in 0..2 {
        let case = request(json!({"submit":false})).await.unwrap();
        assert_eq!(case.status, "HQ_CONFIRMED");
        let p = case.settlement_package.unwrap();
        assert_eq!(p.status, "NEEDS_SOURCE");
        assert_eq!(p.severance_pay_won, None);
        assert_eq!(
            p.missing_source_fields,
            console_hr_adapter_postgres::exits::settlement::missing_wage_source_fields()
        );
        let filed: Value = sqlx::query_scalar(
            "SELECT approval_payload FROM employee_exit_settlement_packages WHERE exit_case_id=$1",
        )
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(filed, json!({}));
    }
    let error = request(json!({"submit":true})).await.unwrap_err();
    assert_eq!(error.code, "validation");
    assert!(draft(&w, id).await.unwrap()["severance_pay_won"].as_i64() > Some(0));
    assert_eq!(
        request(json!({"submit":true})).await.unwrap().status,
        "SUBMITTED"
    );
}
