// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_payroll_adapter_postgres::lifecycle::{self, LifecycleError};
use console_payroll_adapter_postgres::pay_groups::exit_statement::{
    ExitPaymentStatement, ExitRunSubject, submit_in_tx,
};
use console_platform_db::with_org_conn;
use time::macros::{date, datetime};

struct Fixture {
    org: OrgId,
    verifier: UserId,
    reviewer: UserId,
    employee: Uuid,
    entity: Uuid,
    case: Uuid,
    evidence: Uuid,
    runtime: PgPool,
    store: PgPayrollStore,
}

/// A confirmed leaver whose final pay is ready to submit, placed at `site`
/// when one is given.
async fn leaver(pool: &PgPool, slug: &str, site: Option<Uuid>) -> Fixture {
    let org = OrgId::from_uuid(Uuid::new_v4());
    let verifier = seed_org_and_super_admin(pool, *org.as_uuid(), slug).await;
    // rls-arming: ok owner prepares an operating tenant for operational payroll.
    sqlx::query("UPDATE tenant_phase SET phase='OPERATING' WHERE org_id=$1")
        .bind(org.as_uuid())
        .execute(pool)
        .await
        .unwrap();
    pay_access::grant_manage(pool, org, verifier, None).await;
    person_fixtures::bind_user_to_distinct_person(pool, verifier).await;
    let reviewer = seed_active_user(pool, *org.as_uuid(), "MEMBER", "exit-reviewer").await;
    person_fixtures::bind_user_to_distinct_person(pool, reviewer).await;
    let subject_user = seed_active_user(pool, *org.as_uuid(), "MEMBER", "leaver").await;
    let (employee, _) = person_fixtures::bind_user_to_distinct_person(pool, subject_user).await;
    let entity = entity(pool, org).await;
    let runtime = runtime_role_pool(pool).await;
    let store = PgPayrollStore::new(runtime.clone());
    store
        .create_pay_group(org, verifier, input(entity))
        .await
        .unwrap();
    if let Some(site) = site {
        sqlx::query("INSERT INTO workplaces(org_id,id,legal_entity_id,needs_confirmation,created_change_mode) VALUES($1,$2,$3,true,'MIGRATION')")
            .bind(org.as_uuid()).bind(site).bind(entity).execute(pool).await.unwrap();
    }
    // The exit closed the assignment the day after the last day.
    sqlx::query("INSERT INTO employment_assignments(org_id,employee_id,legal_entity_id,workplace_id,valid_from,valid_to,cause,actor_id,command_id) VALUES($1,$2,$3,$4,'2026-01-01','2026-11-02',CASE WHEN $4::uuid IS NULL THEN 'MIGRATION' ELSE 'HIRE' END,$5,gen_random_uuid())")
        .bind(org.as_uuid()).bind(employee).bind(entity).bind(site).bind(verifier.as_uuid()).execute(pool).await.unwrap();
    let case:Uuid=sqlx::query_scalar("INSERT INTO employee_exit_cases(org_id,employee_id,effective_exit_date,site_manager_note,reported_by,status,final_pay_planned_on)
        VALUES ($1,$2,'2026-11-01','exit',$3,'HQ_CONFIRMED','2026-11-04') RETURNING id")
        .bind(org.as_uuid()).bind(employee).bind(verifier.as_uuid()).fetch_one(pool).await.unwrap();
    sqlx::query("INSERT INTO lifecycle_cases(org_id,id,kind,subject_kind,employee_id,trigger_kind,trigger_id,effective_date,template_key,template_version)
        SELECT $1,$2,'EXIT','EMPLOYMENT',$3,'EXIT_CASE',$2,'2026-11-01',template_key,version FROM case_templates WHERE kind='EXIT' ORDER BY version DESC LIMIT 1 ON CONFLICT DO NOTHING")
        .bind(org.as_uuid()).bind(case).bind(employee).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO lifecycle_case_items(org_id,case_id,item_key,source,template_item_version,kind,venue,mode,due_disposition,status,legal,blocks_close)
        VALUES ($1,$2,'X6','TEMPLATE',1,'PAY','OUTSIDE','ATTESTED','RELEASED','OPEN',true,true) ON CONFLICT DO NOTHING")
        .bind(org.as_uuid()).bind(case).execute(pool).await.unwrap();
    let evidence:Uuid=sqlx::query_scalar("INSERT INTO docs_evidence_objects(org_id,code,title,source_type,source_id,classification,admissibility_status,created_by,updated_by)
        VALUES ($1,'EV-SETTLEMENT','Reviewed settlement and destination','external_document','settlement','CONFIDENTIAL','ADMISSIBLE',$2,$2) RETURNING id")
        .bind(org.as_uuid()).bind(verifier.as_uuid()).fetch_one(pool).await.unwrap();
    sqlx::query("INSERT INTO docs_evidence_copies(org_id,evidence_object_id,copy_kind,storage_provider,storage_object_id,digest_sha256,content_type,size_bytes,created_by)
        VALUES($1,$2,'ORIGINAL','secure','worksheet',repeat('a',64),'application/pdf',500,$3)")
        .bind(org.as_uuid()).bind(evidence).bind(verifier.as_uuid()).execute(pool).await.unwrap();
    Fixture {
        org,
        verifier,
        reviewer,
        employee,
        entity,
        case,
        evidence,
        runtime,
        store,
    }
}

async fn submit_final_pay(
    f: &Fixture,
    net: i64,
) -> Result<(Uuid, bool), console_payroll_adapter_postgres::PgPayrollError> {
    let (org, verifier, case, employee, evidence) =
        (f.org, f.verifier, f.case, f.employee, f.evidence);
    with_org_conn(&f.runtime, org, move |tx| {
        Box::pin(async move {
            submit_in_tx(
                tx,
                org,
                verifier,
                ExitRunSubject {
                    case,
                    employee,
                    last_day: date!(2026 - 11 - 01),
                    pay_date: date!(2026 - 11 - 04),
                    package_digest: None,
                },
                &ExitPaymentStatement {
                    kind: console_payroll_adapter_postgres::pay_groups::exit_statement::ExitPaymentComponent::FinalPay,
                    planned_pay_date: "2026-11-04".into(),
                    gross_entitlement_won: 10000,
                    prior_gross_won: 5000,
                    prior_net_won: 4900,
                    deductions_won: 100,
                    net_won: net,
                    statutory_ref: "Reviewed withholding statement".into(),
                    statement_evidence_id: evidence,
                    destination_evidence_id: evidence,
                },
            )
            .await
        })
    })
    .await
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn verified_exit_component_submits_once_and_preserves_its_actual_disbursement(pool: PgPool) {
    let f = leaver(&pool, "exit-verifier", None).await;
    let (org, verifier, reviewer, employee, case) =
        (f.org, f.verifier, f.reviewer, f.employee, f.case);
    let (runtime, store) = (f.runtime.clone(), &f.store);
    let submit = |net| submit_final_pay(&f, net);
    assert!(submit(9900).await.is_err());
    let (run, created) = submit(4900).await.unwrap();
    assert!(created);
    assert_eq!(submit(4900).await.unwrap(), (run, false));
    let calc:(i64,i64,i64)=sqlx::query_as("SELECT gross_won,total_deductions_won,net_won FROM payroll_line_calculations WHERE run_id=$1")
        .bind(run).fetch_one(&pool).await.unwrap();
    assert_eq!(calc, (5000, 100, 4900));
    with_org_conn::<_, _, console_payroll_adapter_postgres::PgPayrollError>(
        &runtime,
        org,
        move |tx| {
            Box::pin(async move {
                assert!(matches!(
                    lifecycle::decide_run_in_tx(tx, run, *verifier.as_uuid(), "APPROVE", None)
                        .await,
                    Err(LifecycleError::SodViolation)
                ));
                lifecycle::decide_run_in_tx(tx, run, *reviewer.as_uuid(), "APPROVE", None)
                    .await
                    .unwrap();
                assert!(
                    lifecycle::schedule_disbursement_in_tx(
                        tx,
                        run,
                        datetime!(2026-11-05 01:00 UTC)
                    )
                    .await
                    .is_err()
                );
                lifecycle::schedule_disbursement_in_tx(tx, run, datetime!(2026-11-04 01:00 UTC))
                    .await
                    .unwrap();
                for status in ["SUBMITTED_TO_BANK", "PAID"] {
                    lifecycle::attest_disbursement_in_tx(
                        tx,
                        run,
                        *reviewer.as_uuid(),
                        status,
                        None,
                    )
                    .await
                    .unwrap();
                }
                Ok(())
            })
        },
    )
    .await
    .unwrap();
    let (receipts, _) = store
        .exit_receipts(org, verifier, case, employee, date!(2026 - 11 - 01))
        .await
        .unwrap();
    assert_eq!(receipts[0].disbursement_status.as_deref(), Some("PAID"));
    assert!(receipts[0].attested_at.is_some());
    let observed:(String,String)=sqlx::query_as("SELECT status,observed_ref->>'table' FROM lifecycle_case_items WHERE case_id=$1 AND item_key='X6'").bind(case).fetch_one(&pool).await.unwrap();
    assert_eq!(
        observed,
        ("DONE_OBSERVED".into(), "payroll_disbursements".into())
    );

    let evidence = f.evidence;
    // A paid settlement run is settled on its own statement and issues no wage statement.
    let issued = with_org_conn::<_, _, console_payroll_adapter_postgres::PgPayrollError>(
        &runtime,
        org,
        move |tx| {
            Box::pin(async move { Ok(lifecycle::load_payslip_issuance_in_tx(tx, run).await.err()) })
        },
    )
    .await
    .unwrap();
    assert!(matches!(issued, Some(LifecycleError::InvalidState(_))));

    // Severance goes to the bank on the package as computed (never certified here) while its figure is unchanged.
    sqlx::query("INSERT INTO employee_exit_settlement_packages(org_id,exit_case_id,employee_id,severance_pay_won) VALUES($1,$2,$3,7000)")
        .bind(org.as_uuid()).bind(case).bind(employee).execute(&pool).await.unwrap();
    sqlx::query("UPDATE employee_exit_cases SET severance_planned_on='2026-11-04' WHERE id=$1")
        .bind(case)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO lifecycle_case_items(org_id,case_id,item_key,source,template_item_version,kind,venue,mode,due_disposition,status,legal,blocks_close)
        VALUES ($1,$2,'X7','TEMPLATE',1,'PAY','OUTSIDE','ATTESTED','RELEASED','OPEN',true,true) ON CONFLICT DO NOTHING")
        .bind(org.as_uuid()).bind(case).execute(&pool).await.unwrap();
    let (severance, _) = with_org_conn(&runtime, org, move |tx| {
        Box::pin(async move {
            submit_in_tx(
                tx,
                org,
                verifier,
                ExitRunSubject {
                    case,
                    employee,
                    last_day: date!(2026 - 11 - 01),
                    pay_date: date!(2026 - 11 - 04),
                    package_digest: Some("b".repeat(64)),
                },
                &ExitPaymentStatement {
                    kind: console_payroll_adapter_postgres::pay_groups::exit_statement::ExitPaymentComponent::SeverancePay,
                    planned_pay_date: "2026-11-04".into(),
                    gross_entitlement_won: 7000,
                    prior_gross_won: 0,
                    prior_net_won: 0,
                    deductions_won: 0,
                    net_won: 7000,
                    statutory_ref: "Reviewed severance statement".into(),
                    statement_evidence_id: evidence,
                    destination_evidence_id: evidence,
                },
            )
            .await
        })
    })
    .await
    .unwrap();
    let bank = |figure: i64| {
        let pool = pool.clone();
        let runtime = runtime.clone();
        async move {
            sqlx::query("UPDATE employee_exit_settlement_packages SET severance_pay_won=$2 WHERE exit_case_id=$1")
                .bind(case).bind(figure).execute(&pool).await.unwrap();
            with_org_conn::<_, _, console_payroll_adapter_postgres::PgPayrollError>(
                &runtime,
                org,
                move |tx| {
                    Box::pin(async move {
                        Ok(lifecycle::attest_disbursement_in_tx(
                            tx,
                            severance,
                            *reviewer.as_uuid(),
                            "SUBMITTED_TO_BANK",
                            None,
                        )
                        .await)
                    })
                },
            )
            .await
            .unwrap()
        }
    };
    with_org_conn::<_, _, console_payroll_adapter_postgres::PgPayrollError>(
        &runtime,
        org,
        move |tx| {
            Box::pin(async move {
                lifecycle::decide_run_in_tx(tx, severance, *reviewer.as_uuid(), "APPROVE", None)
                    .await
                    .unwrap();
                lifecycle::schedule_disbursement_in_tx(
                    tx,
                    severance,
                    datetime!(2026-11-04 01:00 UTC),
                )
                .await
                .unwrap();
                Ok(())
            })
        },
    )
    .await
    .unwrap();
    assert!(matches!(
        bank(7001).await,
        Err(LifecycleError::InvalidState(_))
    ));
    assert!(bank(7000).await.is_ok());
}

/// Final pay is submitted after the last day. A named approver scoped to the
/// legal entity the person left keeps the step, so the run gets its route.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn final_pay_after_the_last_day_keeps_a_named_entity_approver(pool: PgPool) {
    let site = Uuid::new_v4();
    let f = leaver(&pool, "exit-named", Some(site)).await;
    let approver = seed_active_user(&pool, *f.org.as_uuid(), "MEMBER", "entity-approver").await;
    pay_access::grant_manage(&pool, f.org, approver, Some(f.entity)).await;
    // rls-arming: ok owner saves the policy before the runtime submit.
    let policy: Uuid = sqlx::query_scalar("INSERT INTO approval_policies (org_id, doc_class, version, created_by) VALUES ($1, 'payroll_run', 1, $2) RETURNING id")
        .bind(f.org.as_uuid()).bind(f.verifier.as_uuid()).fetch_one(&pool).await.unwrap();
    sqlx::query("INSERT INTO approval_policy_steps (org_id, policy_id, step_order, resolver_kind, user_id) VALUES ($1, $2, 1, 'NAMED_USER', $3)")
        .bind(f.org.as_uuid()).bind(policy).bind(approver.as_uuid()).execute(&pool).await.unwrap();
    let (run, created) = submit_final_pay(&f, 4900).await.unwrap();
    assert!(created);
    let placed: (Option<Uuid>, Option<Uuid>, Option<Uuid>) = sqlx::query_as(
        "SELECT l.legal_entity_id, l.workplace_id, s.assigned_user_id FROM payroll_draft_lines l \
         JOIN payroll_run_approval_steps s ON s.run_id = l.run_id WHERE l.run_id = $1",
    )
    .bind(run)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        placed,
        (Some(f.entity), Some(site), Some(*approver.as_uuid()))
    );
}

#[path = "exit_payment_release.rs"]
mod release;
