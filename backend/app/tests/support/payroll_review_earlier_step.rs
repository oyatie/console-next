// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who decided an earlier step, and whom it was decided for, never review a later step
//! approved alone.
use super::*;

/// Whoever decided an earlier step of the round could not decide the step approved alone, so
/// has no say over its review; someone who could still records it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_earlier_steps_decider_never_reviews_a_later_solo_approval(pool: PgPool) {
    let (org, maker, earlier) = fixtures::setup(&pool).await;
    let reviewer_user = http::add_user(&pool, org, &["EXECUTIVE"]).await;
    people::bind_user_to_distinct_person(&pool, reviewer_user).await;
    for user in [maker, earlier, reviewer_user] {
        pay_view::grant_manage(&pool, OrgId::from_uuid(org), user, None).await;
    }
    let roles = ["payroll_run_manage", "payroll_run_manage"];
    let solo = approved(&pool, org, (maker, earlier), &roles, 1).await;
    let item = format!("sole_holder_review:{solo}");
    let party = fixtures::ctx(&pool, org, earlier, &["EXECUTIVE"], None).await;
    assert_eq!(reviews(&party).await, Vec::<String>::new());
    assert_eq!(review(&party, &item, None).await.0, StatusCode::NOT_FOUND);
    let reviewer = fixtures::ctx(&pool, org, reviewer_user, &["EXECUTIVE"], None).await;
    assert_eq!(reviews(&reviewer).await, std::slice::from_ref(&item));
}

/// An earlier step decided on someone's behalf bars that someone too, on any account of theirs.
/// While the earlier decider's or that person's account is not linked, whether the reviewer is
/// someone else cannot be known: the review waits in the inbox and recording it is refused.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_earlier_delegator_never_reviews_and_an_unlinked_one_leaves_it_waiting(pool: PgPool) {
    let (org, maker, delegate) = fixtures::setup(&pool).await;
    let [delegator, twin, reviewer_user] = [
        http::add_user(&pool, org, &["EXECUTIVE"]).await,
        http::add_user(&pool, org, &["EXECUTIVE"]).await,
        http::add_user(&pool, org, &["EXECUTIVE"]).await,
    ];
    let (_, person) = people::bind_user_to_distinct_person(&pool, delegator).await;
    people::bind_user_to_person(&pool, twin, person).await;
    people::bind_user_to_distinct_person(&pool, reviewer_user).await;
    for user in [maker, delegate, delegator, twin, reviewer_user] {
        pay_view::grant_manage(&pool, OrgId::from_uuid(org), user, None).await;
    }
    let roles = ["payroll_run_manage", "payroll_run_manage"];
    let solo = approved(&pool, org, (maker, delegate), &roles, 1).await;
    sqlx::query(
        "WITH decided AS (DELETE FROM payroll_run_approval_steps WHERE org_id = $1 AND step_order = 1 RETURNING *) \
         INSERT INTO payroll_run_approval_steps \
         (org_id, run_id, round, step_order, step_kind, role_key, decision, decided_by, decided_at, acted_as_delegate_for) \
         SELECT org_id, run_id, round, step_order, step_kind, role_key, decision, decided_by, decided_at, $2 FROM decided",
    )
    .bind(org)
    .bind(*delegator.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    let item = format!("sole_holder_review:{solo}");
    for user in [delegate, delegator, twin] {
        let party = fixtures::ctx(&pool, org, user, &["EXECUTIVE"], None).await;
        assert_eq!(reviews(&party).await, Vec::<String>::new());
        assert_eq!(review(&party, &item, None).await.0, StatusCode::NOT_FOUND);
    }
    let reviewer = fixtures::ctx(&pool, org, reviewer_user, &["EXECUTIVE"], None).await;
    // Independent of everyone: only the step-up is still missing.
    assert_eq!(
        review(&reviewer, &item, None).await.0,
        StatusCode::PRECONDITION_REQUIRED
    );
    for unlinked in [delegator, delegate] {
        sqlx::query(
            "INSERT INTO person_binding_reviews (org_id, subject_kind, subject_id, reason, evidence) \
             VALUES ($1, 'ACCOUNT', $2, 'NUMBER_BIRTH_AMBIGUOUS', '{}')",
        )
        .bind(org)
        .bind(*unlinked.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(reviews(&reviewer).await, std::slice::from_ref(&item));
        let (status, refused) = review(&reviewer, &item, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
        assert_eq!(
            refused["error"]["code"],
            "approvals.refuse.sole_holder_review_unbound"
        );
        sqlx::query("DELETE FROM person_binding_reviews WHERE org_id = $1 AND subject_id = $2")
            .bind(org)
            .bind(*unlinked.as_uuid())
            .execute(&pool)
            .await
            .unwrap();
    }
    assert_eq!(recorded(&pool, org).await, 0);
}
