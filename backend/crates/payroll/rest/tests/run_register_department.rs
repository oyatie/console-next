// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]
//! A department is narrower than the site even for an ordinary pay group.
#[path = "support/toggled_harness.rs"]
mod harness;
#[path = "run_register_department/leavers.rs"]
mod leavers;
#[path = "run_register_department/moves.rs"]
mod moves;
#[path = "fixtures/pay_view.rs"]
mod pay_view;
#[path = "run_register_department/scale.rs"]
mod scale;
#[path = "run_register_department/world.rs"]
mod world;

use harness::{Harness, call};
use http::StatusCode;
use sqlx::PgPool;
use uuid::Uuid;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn department_payroll_requires_current_and_recorded_owner_in_the_same_snapshot(pool: PgPool) {
    let h = Harness::new(pool, "department-register").await;
    let viewer = h.user("department-pay").await;
    let (run, employee) = h.run_with_line("CALCULATED", viewer).await;
    let (outside, sibling) = h.run_with_line("CALCULATED", viewer).await;
    let grant = pay_view::grant_view(&h.pool, h.org, viewer, None).await;
    let org = *h.org.as_uuid();
    let actor = *viewer.as_uuid();
    let [site, unit, other] = std::array::from_fn(|_| Uuid::new_v4());
    // rls-arming: ok owner builds historical fixture rows only. HTTP reads use console_rt.
    let mut tx = h.pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    let entity: Uuid = sqlx::query_scalar(
        "SELECT g.legal_entity_id FROM payroll_draft_runs r JOIN pay_groups g ON g.id=r.pay_group_id WHERE r.id=$1",
    ).bind(run).fetch_one(tx.as_mut()).await.unwrap();
    sqlx::query(
        "INSERT INTO workplaces (org_id,id,legal_entity_id,needs_confirmation,created_change_mode)
        VALUES ($1,$2,$3,true,'MIGRATION')",
    )
    .bind(org)
    .bind(site)
    .bind(entity)
    .execute(tx.as_mut())
    .await
    .unwrap();
    for (id, dept) in [(employee, unit), (sibling, other)] {
        sqlx::query("INSERT INTO org_units (org_id,id) VALUES ($1,$2)")
            .bind(org)
            .bind(dept)
            .execute(tx.as_mut())
            .await
            .unwrap();
        sqlx::query("INSERT INTO org_unit_revisions (org_id,org_unit_id,version,command_id,actor_id,payload_digest,attributes,receipt)
            VALUES ($1,$2,1,gen_random_uuid(),$3,decode(repeat('ab',32),'hex'),
            '{\"kind\":\"department\",\"name\":\"Team\",\"status\":\"active\"}','{}')")
            .bind(org).bind(dept).bind(actor).execute(tx.as_mut()).await.unwrap();
        sqlx::query("INSERT INTO org_unit_placements
            (org_id,org_unit_id,legal_entity_id,workplace_id,represents_workplace,valid_from,change_mode,command_id)
            VALUES ($1,$2,$3,$4,false,'2020-01-01','MIGRATION',gen_random_uuid())")
            .bind(org).bind(dept).bind(entity).bind(site).execute(tx.as_mut()).await.unwrap();
        sqlx::query(
            "INSERT INTO employment_assignments
            (org_id,employee_id,legal_entity_id,workplace_id,valid_from,cause,actor_id,command_id)
            VALUES ($1,$2,$3,$4,'2020-01-02','HIRE',$5,gen_random_uuid())",
        )
        .bind(org)
        .bind(id)
        .bind(entity)
        .bind(site)
        .bind(actor)
        .execute(tx.as_mut())
        .await
        .unwrap();
        sqlx::query("UPDATE employees SET org_unit_id=$2 WHERE id=$1")
            .bind(id)
            .bind(dept)
            .execute(tx.as_mut())
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO employee_lifecycle_events
          (org_id,employee_id,event_type,to_status,to_org_unit_id,effective_date,comment,created_by)
          VALUES ($1,$2,'ONBOARD','ACTIVE',$3,'2020-01-02','hire',$4)",
        )
        .bind(org)
        .bind(id)
        .bind(dept)
        .bind(actor)
        .execute(tx.as_mut())
        .await
        .unwrap();
    }
    sqlx::query("UPDATE access_grants SET scope_kind='DEPARTMENT',org_unit_id=$2 WHERE id=$1")
        .bind(grant)
        .bind(unit)
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query("UPDATE payroll_draft_lines SET legal_entity_id=$2, workplace_id=$3, org_unit_id=$4 WHERE run_id=$1")
        .bind(run).bind(entity).bind(site).bind(unit).execute(tx.as_mut()).await.unwrap();
    // A same-site sibling, a line with a stale copy of the unit, and an unplaced line.
    for (name, id, owner) in [
        ("A Sibling", Some(sibling), other),
        ("B Wrong owner", Some(employee), other),
        ("C No employee", None, unit),
    ] {
        sqlx::query("INSERT INTO payroll_draft_lines
            (org_id,run_id,employee_id,employee_source_key,employee_display_name,employee_company,
             gross_pay_source_present,net_pay_source_present,bank_account_registered,nts_tax_row_status,
             calculation_status,legal_entity_id,workplace_id,org_unit_id)
            VALUES ($1,$2,$3,$4,$4,'Hidden',true,true,false,'VERIFIED_SOURCE_ROW','READY_FOR_REVIEW',$5,$6,$7)")
            .bind(org).bind(run).bind(id).bind(name).bind(entity).bind(site).bind(owner)
            .execute(tx.as_mut()).await.unwrap();
    }
    sqlx::query("INSERT INTO payroll_line_calculations
          (org_id,run_id,line_id,version,gross_won,deductions,total_deductions_won,net_won,tax_table_version)
          SELECT org_id,run_id,id,1,3000000,'[]',300000,2700000,'NTS-2026' FROM payroll_draft_lines WHERE run_id=$1")
        .bind(run).execute(tx.as_mut()).await.unwrap();
    // Why the whole run was sent back can name people outside the reader's part of it.
    sqlx::query("INSERT INTO payroll_run_approval_steps
            (org_id,run_id,round,step_order,step_kind,role_key,decision,decided_by,decided_at,comment)
            VALUES ($1,$2,1,1,'APPROVE','payroll_run_manage','REJECTED',$3,now(),'Hidden')")
        .bind(org).bind(run).bind(*viewer.as_uuid()).execute(tx.as_mut()).await.unwrap();
    tx.commit().await.unwrap();

    let app = h.app(&[]).await;
    let token = h.token(viewer).await;
    let base = "/api/v1/payroll/runs";
    let path = format!("{base}/{run}?limit=1");
    let (status, page) = call(&app, &token, "GET", base, None).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["total"], 1);
    assert_eq!(page["items"][0]["id"], run.to_string());
    let (status, detail) = call(&app, &token, "GET", &path, None).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["lines_total"], 1);
    assert_eq!(detail["lines"][0]["employee_id"], employee.to_string());
    assert_eq!(detail["calculation"]["total_net_won"], 2_700_000);
    assert_eq!(detail["can_export"], false);
    assert_eq!(detail["scope_limited"], true);
    assert!(detail["rejection"].is_null(), "{detail}");
    assert!(!detail.to_string().contains("Hidden"));
    // Nobody on the run has an account on file. The reader counts their own person only, and
    // still counts nobody once that one has an account while the sibling has none.
    let missing_only = format!("{path}&missing_bank_only=true");
    for missing in [1, 0] {
        for path in [&path, &missing_only] {
            let (status, detail) = call(&app, &token, "GET", path, None).await;
            assert_eq!(status, StatusCode::OK, "{detail}");
            assert_eq!(detail["missing_bank_account_count"], missing, "{path}");
            assert!(!detail.to_string().contains("Hidden"), "{path}");
        }
        let (_, listed) = call(&app, &token, "GET", &missing_only, None).await;
        assert_eq!(listed["lines_total"], missing);
        if missing == 1 {
            h.account_on_file(employee, viewer, true).await;
        }
    }
    let (_, search) = call(&app, &token, "GET", &format!("{path}&q=Sibling"), None).await;
    assert_eq!(search["lines_total"], 0);
    assert_eq!(
        call(&app, &token, "GET", &format!("{base}/{outside}"), None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    // rls-arming: ok simulate a same-site transfer after the payroll period.
    let mut tx = h.pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query("UPDATE employees SET org_unit_id=$2 WHERE id=$1")
        .bind(employee)
        .bind(other)
        .execute(tx.as_mut())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        call(&app, &token, "GET", &path, None).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(call(&app, &token, "GET", base, None).await.1["total"], 0);
}
