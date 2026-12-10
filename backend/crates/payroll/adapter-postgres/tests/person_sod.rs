#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#[path = "../../../../test-support/person_fixtures.rs"]
mod person_fixtures;

use console_kernel_core::{OrgId, UserId};
use console_payroll_adapter_postgres::lifecycle::{LifecycleError, decide_run_in_tx};
use console_platform_test_support::{
    runtime_role_pool, seed_active_user, seed_org_and_super_admin,
};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn approvals_and_rejections_refuse_shared_identities_and_preserve_the_run(pool: PgPool) {
    let org = OrgId::from_uuid(Uuid::new_v4());
    let maker = seed_org_and_super_admin(&pool, *org.as_uuid(), "person-payroll").await;
    let (_, person) = person_fixtures::bind_user_to_distinct_person(&pool, maker).await;
    let same = seed_active_user(&pool, *org.as_uuid(), "ADMIN", "same").await;
    person_fixtures::bind_user_to_person(&pool, same, person).await;
    let checker = seed_active_user(&pool, *org.as_uuid(), "ADMIN", "independent").await;
    person_fixtures::bind_user_to_distinct_person(&pool, checker).await;
    let same_person_alias =
        seed_active_user(&pool, *org.as_uuid(), "ADMIN", "same-person-alias").await;
    person_fixtures::bind_user_to_person(&pool, same_person_alias, person).await;
    let unknown = UserId::new();
    assert_ne!(maker, same);
    let rt = runtime_role_pool(&pool).await;
    for (submitter, decider) in [
        (Some(maker), maker),
        (Some(maker), unknown),
        (Some(maker), same),
        (Some(maker), same_person_alias),
        (Some(same_person_alias), maker),
        (None, checker),
        (Some(maker), UserId::new()),
    ] {
        let run: Uuid = sqlx::query_scalar("INSERT INTO payroll_draft_runs (org_id,period_start,period_end,source_label,status,submitted_by) VALUES ($1,'2026-01-01','2026-01-31',$2,'SUBMITTED',$3) RETURNING id")
            .bind(org.as_uuid()).bind(Uuid::new_v4().to_string()).bind(submitter.map(|u| *u.as_uuid()))
            .fetch_one(&pool).await.unwrap();
        let before = snapshot(&pool, run).await;
        for decision in ["APPROVE", "REJECT", "APPROVE"] {
            let mut tx = rt.begin().await.unwrap();
            sqlx::query("SELECT set_config('app.current_org',$1,true)")
                .bind(org.to_string())
                .execute(tx.as_mut())
                .await
                .unwrap();
            let err = decide_run_in_tx(&mut tx, run, *decider.as_uuid(), decision, Some("review"))
                .await
                .expect_err("shared identity or missing account must refuse");
            assert!(matches!(
                err,
                LifecycleError::SodViolation | LifecycleError::IdentityUnbound
            ));
            tx.rollback().await.unwrap();
            assert_eq!(snapshot(&pool, run).await, before);
        }
    }
    for unlinked in [None, Some(maker), Some(checker)] {
        if let Some(account) = unlinked {
            sqlx::query("UPDATE users SET employee_id=NULL WHERE id=$1")
                .bind(account.as_uuid())
                .execute(&pool)
                .await
                .unwrap();
        }
        let run: Uuid = sqlx::query_scalar("INSERT INTO payroll_draft_runs (org_id,period_start,period_end,source_label,status,submitted_by) VALUES ($1,'2026-02-01','2026-02-28',$2,'SUBMITTED',$3) RETURNING id")
            .bind(org.as_uuid()).bind(Uuid::new_v4().to_string()).bind(maker.as_uuid()).fetch_one(&pool).await.unwrap();
        let mut tx = rt.begin().await.unwrap();
        sqlx::query("SELECT set_config('app.current_org',$1,true)")
            .bind(org.to_string())
            .execute(tx.as_mut())
            .await
            .unwrap();
        let result = decide_run_in_tx(&mut tx, run, *checker.as_uuid(), "APPROVE", None).await;
        if unlinked.is_none() {
            result.unwrap();
            tx.commit().await.unwrap();
            assert_eq!(snapshot(&pool, run).await.0["status"], "APPROVED");
        } else {
            assert!(matches!(result, Err(LifecycleError::IdentityUnbound)));
            tx.rollback().await.unwrap();
            assert_eq!(snapshot(&pool, run).await.0["status"], "SUBMITTED");
        }
    }
}

async fn snapshot(pool: &PgPool, run: Uuid) -> (Value, i64) {
    sqlx::query_as("SELECT to_jsonb(r), (SELECT count(*) FROM audit_events) FROM payroll_draft_runs r WHERE id=$1")
        .bind(run).fetch_one(pool).await.unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn unbound_maker_or_checker_has_its_own_refusal(pool: PgPool) {
    let org = OrgId::from_uuid(Uuid::new_v4());
    let maker = seed_org_and_super_admin(&pool, *org.as_uuid(), "unbound-payroll").await;
    let checker = seed_active_user(&pool, *org.as_uuid(), "ADMIN", "checker").await;
    let run:Uuid=sqlx::query_scalar("INSERT INTO payroll_draft_runs(org_id,period_start,period_end,source_label,status,submitted_by) VALUES($1,'2026-01-01','2026-01-31','unbound','SUBMITTED',$2) RETURNING id").bind(org.as_uuid()).bind(maker.as_uuid()).fetch_one(&pool).await.unwrap();
    let rt = runtime_role_pool(&pool).await;
    person_fixtures::bind_user_to_distinct_person(&pool, maker).await;
    person_fixtures::bind_user_to_distinct_person(&pool, checker).await;
    for (case, maker, checker) in
        person_fixtures::unverified_decision_parties(&pool, maker, checker).await
    {
        sqlx::query("UPDATE payroll_draft_runs SET submitted_by=$2 WHERE id=$1")
            .bind(run)
            .bind(maker.as_uuid())
            .execute(&pool)
            .await
            .unwrap();
        let before = snapshot(&pool, run).await;
        let mut tx = rt.begin().await.unwrap();
        sqlx::query("SELECT set_config('app.current_org',$1,true)")
            .bind(org.to_string())
            .execute(tx.as_mut())
            .await
            .unwrap();
        let error = decide_run_in_tx(&mut tx, run, *checker.as_uuid(), "APPROVE", None)
            .await
            .unwrap_err()
            .into_kernel_error();
        assert_eq!(
            error.code,
            Some("payroll.refuse.identity_unbound"),
            "{case}"
        );
        tx.rollback().await.unwrap();
        assert_eq!(snapshot(&pool, run).await, before);
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn self_prepared_payroll_approval_raises_idempotent_finding(pool: PgPool) {
    let org = OrgId::from_uuid(Uuid::new_v4());
    let creator_approver =
        seed_org_and_super_admin(&pool, *org.as_uuid(), "payroll-self-prep").await;
    person_fixtures::bind_user_to_distinct_person(&pool, creator_approver).await;
    let submitter = seed_active_user(&pool, *org.as_uuid(), "ADMIN", "submitter").await;
    person_fixtures::bind_user_to_distinct_person(&pool, submitter).await;
    let run: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_draft_runs (org_id,period_start,period_end,source_label,status,created_by,submitted_by) \
         VALUES ($1,'2026-04-01','2026-04-30',$2,'SUBMITTED',$3,$4) RETURNING id",
    )
    .bind(org.as_uuid())
    .bind(Uuid::new_v4().to_string())
    .bind(creator_approver.as_uuid())
    .bind(submitter.as_uuid())
    .fetch_one(&pool)
    .await
    .unwrap();

    let rt = runtime_role_pool(&pool).await;
    let mut tx = rt.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    decide_run_in_tx(&mut tx, run, *creator_approver.as_uuid(), "APPROVE", None)
        .await
        .unwrap();
    // Re-upserting the same (org, detector, entity) key remains idempotent.
    let entity_id = run.to_string();
    console_platform_db::upsert_open_finding_tx(
        &mut tx,
        org,
        console_platform_db::OpenFinding {
            detector_id: "anomaly.self_approval",
            entity_type: "payroll_draft_run",
            entity_id: &entity_id,
            branch_id: None,
            subject_user_id: Some(*creator_approver.as_uuid()),
            score: 1.0,
            severity: "HIGH",
            evidence: serde_json::json!({"action":"payroll_run.decision.approve"}),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let rows: Vec<(String, Option<Uuid>, Option<Uuid>, String)> = sqlx::query_as(
        "SELECT detector_id, branch_id, subject_user_id, status FROM governance_findings \
         WHERE org_id=$1 AND entity_type='payroll_draft_run' AND entity_id=$2",
    )
    .bind(org.as_uuid())
    .bind(&entity_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0],
        (
            "anomaly.self_approval".into(),
            None,
            Some(*creator_approver.as_uuid()),
            "OPEN".into(),
        )
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn decider_own_payroll_line_raises_finding_and_finding_failure_never_blocks_approval(
    pool: PgPool,
) {
    let org = OrgId::from_uuid(Uuid::new_v4());
    let maker = seed_org_and_super_admin(&pool, *org.as_uuid(), "payroll-own-line").await;
    let (maker_emp, _) = person_fixtures::bind_user_to_distinct_person(&pool, maker).await;
    let approver = seed_active_user(&pool, *org.as_uuid(), "ADMIN", "approver").await;
    let (approver_emp, approver_person) =
        person_fixtures::bind_user_to_distinct_person(&pool, approver).await;
    let alias_user = seed_active_user(&pool, *org.as_uuid(), "ADMIN", "approver-alias").await;
    let alias_emp = person_fixtures::bind_user_to_person(&pool, alias_user, approver_person).await;
    let rt = runtime_role_pool(&pool).await;

    let seed_run = |month: &'static str, line_emp: Uuid, key: &'static str| {
        let pool = pool.clone();
        async move {
            let run: Uuid = sqlx::query_scalar(
                "INSERT INTO payroll_draft_runs (org_id,period_start,period_end,source_label,status,created_by,submitted_by) \
                 VALUES ($1,$2::date,$2::date+27,$3,'SUBMITTED',$4,$4) RETURNING id",
            )
            .bind(org.as_uuid()).bind(month).bind(key).bind(maker.as_uuid())
            .fetch_one(&pool).await.unwrap();
            sqlx::query(
                "INSERT INTO payroll_draft_lines (org_id,run_id,employee_id,employee_source_key,employee_display_name,employee_company) \
                 VALUES ($1,$2,$3,$4,'Worker','ACME')",
            )
            .bind(org.as_uuid()).bind(run).bind(line_emp).bind(key)
            .execute(&pool).await.unwrap();
            run
        }
    };
    for (month, line_emp, key, expect_finding) in [
        ("2026-05-01", maker_emp, "other-worker", false),
        ("2026-06-01", approver_emp, "direct-self", true),
        ("2026-07-01", alias_emp, "same-person-alias", true),
    ] {
        let run = seed_run(month, line_emp, key).await;
        let mut tx = rt.begin().await.unwrap();
        sqlx::query("SELECT set_config('app.current_org',$1,true)")
            .bind(org.to_string())
            .execute(tx.as_mut())
            .await
            .unwrap();
        decide_run_in_tx(&mut tx, run, *approver.as_uuid(), "APPROVE", None)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let evidence: Option<Value> = sqlx::query_scalar(
            "SELECT evidence FROM governance_findings WHERE org_id=$1 AND entity_type='payroll_draft_run' AND entity_id=$2",
        )
        .bind(org.as_uuid()).bind(run.to_string()).fetch_optional(&pool).await.unwrap();
        assert_eq!(evidence.is_some(), expect_finding, "{key}");
        if let Some(ev) = evidence {
            assert_eq!(ev["self_prepared"]["own_line_in_run"], true, "{key}");
        }
    }

    sqlx::raw_sql(
        "CREATE FUNCTION fail_payroll_finding() RETURNS trigger LANGUAGE plpgsql AS \
         $$ BEGIN RAISE EXCEPTION 'forced governance_findings failure'; END $$; \
         CREATE TRIGGER trg_fail_payroll_finding BEFORE INSERT ON governance_findings \
         FOR EACH ROW EXECUTE FUNCTION fail_payroll_finding();",
    )
    .execute(&pool)
    .await
    .unwrap();
    let run = seed_run("2026-08-01", approver_emp, "fail-open").await;
    let mut tx = rt.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    decide_run_in_tx(&mut tx, run, *approver.as_uuid(), "APPROVE", None)
        .await
        .expect("finding insert failure must not fail payroll approval");
    tx.commit().await.unwrap();
    assert_eq!(snapshot(&pool, run).await.0["status"], "APPROVED");
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM governance_findings WHERE org_id=$1 AND entity_id=$2",
    )
    .bind(org.as_uuid())
    .bind(run.to_string())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 0);
}
