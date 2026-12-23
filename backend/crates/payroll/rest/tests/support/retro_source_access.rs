// SPDX-License-Identifier: LicenseRef-Proprietary
//! A settlement draws only on a source run whose pay group the operator may manage. A restricted run is never
//! settled from, listed or withdrawn, and reads exactly as no run at all; nor does a run tell anything of a
//! person's earlier pay before it checks that the person has a line on it.
use super::*;

async fn restrict(h: &Harness, run: Uuid) {
    sqlx::query(
        "UPDATE pay_groups SET sensitive = true \
         WHERE id = (SELECT pay_group_id FROM payroll_draft_runs WHERE id = $1)",
    )
    .bind(run)
    .execute(&h.pool)
    .await
    .unwrap();
}

/// The refusal without its per-request fields.
fn refusal(body: &Value) -> (Value, Value) {
    (
        body["error"]["code"].clone(),
        body["error"]["message"].clone(),
    )
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_restricted_source_run_is_never_settled_listed_or_withdrawn(pool: PgPool) {
    let h = Harness::new(pool, "retro-source-access").await;
    let operator = h.user("operator").await;
    pay_view::grant_pay_levels(&h.pool, h.org, operator, &["view", "edit"]).await;
    let app = h.app(&["payroll-retro"]).await;
    let token = h.token(operator).await;
    let (source, person) = h.run_with_line("PAID", operator).await;
    provisional_calculation(&h, source, 3_000).await;
    let entity = run_entity(&h, source).await;
    employ(&h, source, person, entity).await;
    let (target, _) = h.run_with_line("READY_FOR_REVIEW", operator).await;
    let settle = json!({
        "employee_id": person, "adjustment_kind": "PROVISIONAL_SETTLEMENT",
        "source_period": "2026-11", "reason": "Rate confirmed",
    });
    let mut unknown = settle.clone();
    unknown["source_run_id"] = json!(Uuid::new_v4());

    // No line for the person on this run: nothing is said of their earlier pay.
    let (status, no_line) = post_retro(&app, &token, target, settle.clone()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{no_line}");
    let (_, no_line_unknown) = post_retro(&app, &token, target, unknown.clone()).await;
    assert_eq!(refusal(&no_line), refusal(&no_line_unknown));

    // With a line, a source run in a restricted pay group answers as a run that does not exist.
    employ(&h, target, person, entity).await;
    restrict(&h, source).await;
    let (missing_status, missing) = post_retro(&app, &token, target, unknown).await;
    assert_eq!(
        missing_status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{missing}"
    );
    let mut named = settle.clone();
    named["source_run_id"] = json!(source);
    for body in [named, settle.clone()] {
        let (status, answer) = post_retro(&app, &token, target, body).await;
        assert_eq!(
            (status, refusal(&answer)),
            (missing_status, refusal(&missing)),
            "{answer}"
        );
    }

    // Nor does the restricted run make a visible one ambiguous.
    let (visible, _) = h.run_with_line("PAID", operator).await;
    employ(&h, visible, person, entity).await;
    provisional_calculation(&h, visible, 1_000).await;
    let (status, created) = post_retro(&app, &token, target, settle.clone()).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["source_run_id"], json!(visible), "{created}");
    let uri = format!("/api/v1/payroll/runs/{target}/retro-adjustments");
    let (_, listed) = call(&app, &token, "GET", &uri, None).await;
    assert_eq!(listed["total"], 1, "{listed}");

    // Once that run's pay group is restricted too, its settlement is neither listed nor withdrawn.
    restrict(&h, visible).await;
    let (status, listed) = call(&app, &token, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    assert_eq!(
        (listed["total"].clone(), listed["items"].clone()),
        (json!(0), json!([]))
    );
    let mut withdraw = settle;
    withdraw["withdraws_adjustment_id"] = created["id"].clone();
    let (status, refused) = post_retro(&app, &token, target, withdraw.clone()).await;
    withdraw["withdraws_adjustment_id"] = json!(Uuid::new_v4());
    let (absent_status, absent) = post_retro(&app, &token, target, withdraw).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(
        (status, refusal(&refused)),
        (absent_status, refusal(&absent))
    );
}
