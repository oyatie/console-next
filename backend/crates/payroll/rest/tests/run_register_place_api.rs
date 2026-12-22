// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]
//! The run register is a list of employees, so it filters by legal entity and workplace
//! on the server: the page and its total count only the chosen place.

#[path = "support/toggled_harness.rs"]
mod harness;
#[path = "fixtures/pay_view.rs"]
mod pay_view;

use harness::{Harness, call};
use http::StatusCode;
use sqlx::PgPool;
use uuid::Uuid;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_register_filters_by_legal_entity_and_workplace(pool: PgPool) {
    let h = Harness::new(pool, "register-place").await;
    let viewer = h.user("viewer").await;
    pay_view::grant_pay_levels(&h.pool, h.org, viewer, &["view"]).await;
    let (run, _) = h.run_with_line("CALCULATED", viewer).await;
    let (entity_a, entity_b, site_a1, site_a2) = (
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
    );
    sqlx::query(
        "UPDATE payroll_draft_lines SET legal_entity_id = $2, workplace_id = $3 WHERE run_id = $1",
    )
    .bind(run)
    .bind(entity_a)
    .bind(site_a1)
    .execute(&h.pool)
    .await
    .unwrap();
    for (key, name, entity, site) in [
        ("a2", "Park Synthetic", entity_a, site_a2),
        ("b1", "Lee Synthetic", entity_b, Uuid::new_v4()),
    ] {
        // rls-arming: ok owner seeds lines before requests use console_rt.
        sqlx::query(
            "INSERT INTO payroll_draft_lines (org_id, run_id, employee_source_key, employee_display_name, \
             employee_company, gross_pay_source_present, net_pay_source_present, bank_account_registered, \
             nts_tax_row_status, calculation_status, legal_entity_id, workplace_id) \
             VALUES ($1, $2, $3, $4, 'Synthetic Co.', true, true, true, 'VERIFIED_SOURCE_ROW', 'READY_FOR_REVIEW', $5, $6)",
        )
        .bind(h.org.as_uuid())
        .bind(run)
        .bind(key)
        .bind(name)
        .bind(entity)
        .bind(site)
        .execute(&h.pool)
        .await
        .unwrap();
    }
    let app = h.app(&[]).await;
    let token = h.token(viewer).await;
    let page = |query: String| format!("/api/v1/payroll/runs/{run}?{query}");

    let (status, all) = call(&app, &token, "GET", &page(String::new()), None).await;
    assert_eq!(status, StatusCode::OK, "{all}");
    assert_eq!(all["lines_total"], 3);

    let (_, entity) = call(
        &app,
        &token,
        "GET",
        &page(format!("legal_entity_id={entity_a}")),
        None,
    )
    .await;
    assert_eq!(entity["lines_total"], 2, "{entity}");

    let (_, site) = call(
        &app,
        &token,
        "GET",
        &page(format!("workplace_id={site_a2}&limit=1")),
        None,
    )
    .await;
    assert_eq!(site["lines_total"], 1, "{site}");
    assert_eq!(site["lines"][0]["employee_display_name"], "Park Synthetic");

    let both = format!("legal_entity_id={entity_b}&workplace_id={site_a1}");
    let (_, none) = call(&app, &token, "GET", &page(both), None).await;
    assert_eq!(none["lines_total"], 0, "{none}");
}

/// A mixed run contains one strictly local line, one transfer each way and one
/// unresolved employee. Neither searching nor paging should expose their existence.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn scoped_register_intersects_live_and_owning_sites_before_totals(pool: PgPool) {
    let h = Harness::new(pool, "register-transfer").await;
    let viewer = h.user("local").await;
    let (run, employee) = h.run_with_line("CALCULATED", viewer).await;
    let (outside, moved) = h.run_with_line("CALCULATED", viewer).await;
    h.account_on_file(employee, viewer, true).await;
    let org = *h.org.as_uuid();
    let entity = |run: Uuid| {
        let pool = h.pool.clone();
        async move {
            sqlx::query_scalar::<_, Uuid>(
                "SELECT g.legal_entity_id FROM payroll_draft_runs r JOIN pay_groups g ON g.id=r.pay_group_id WHERE r.id=$1",
            ).bind(run).fetch_one(&pool).await.unwrap()
        }
    };
    let (local, remote) = (entity(run).await, entity(outside).await);
    let (here, there) = (Uuid::new_v4(), Uuid::new_v4());
    let grant = pay_view::grant_view(&h.pool, h.org, viewer, Some(local)).await;
    // rls-arming: ok owner creates historical and current placements before HTTP reads as console_rt.
    let mut tx = h.pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    for (id, site, company) in [(employee, here, local), (moved, there, remote)] {
        sqlx::query("INSERT INTO workplaces (org_id,id,legal_entity_id,needs_confirmation,created_change_mode)
             VALUES ($1,$2,$3,true,'MIGRATION')")
            .bind(org).bind(site).bind(company).execute(tx.as_mut()).await.unwrap();
        sqlx::query(
            "INSERT INTO employment_assignments
            (org_id,employee_id,legal_entity_id,workplace_id,valid_from,cause,actor_id,command_id)
            VALUES ($1,$2,$3,$4,'2020-01-02','HIRE',$5,gen_random_uuid())",
        )
        .bind(org)
        .bind(id)
        .bind(company)
        .bind(site)
        .bind(viewer.as_uuid())
        .execute(tx.as_mut())
        .await
        .unwrap();
    }
    sqlx::query(
        "UPDATE payroll_draft_lines SET legal_entity_id=$2, workplace_id=$3 WHERE run_id=$1",
    )
    .bind(run)
    .bind(local)
    .bind(here)
    .execute(tx.as_mut())
    .await
    .unwrap();
    for (name, id, site, company) in [
        ("A Moved Away", Some(moved), here, local),
        ("B Moved Here", Some(employee), there, remote),
        ("C Missing", None, here, local),
    ] {
        sqlx::query("INSERT INTO payroll_draft_lines
            (org_id,run_id,employee_id,employee_source_key,employee_display_name,employee_company,
             gross_pay_source_present,net_pay_source_present,bank_account_registered,nts_tax_row_status,
             calculation_status,legal_entity_id,workplace_id)
            VALUES ($1,$2,$3,$4,$4,'Hidden',true,true,false,'VERIFIED_SOURCE_ROW','READY_FOR_REVIEW',$5,$6)")
            .bind(org).bind(run).bind(id).bind(name).bind(company).bind(site)
            .execute(tx.as_mut()).await.unwrap();
    }
    sqlx::query("INSERT INTO payroll_line_calculations
          (org_id,run_id,line_id,version,gross_won,deductions,total_deductions_won,net_won,tax_table_version)
          SELECT org_id,run_id,id,1,3000000,'[]',300000,2700000,'NTS-2026' FROM payroll_draft_lines WHERE run_id=$1")
        .bind(run).execute(tx.as_mut()).await.unwrap();
    tx.commit().await.unwrap();

    let app = h.app(&[]).await;
    let token = h.token(viewer).await;
    let base = "/api/v1/payroll/runs";
    let (status, page) = call(&app, &token, "GET", &format!("{base}?limit=1"), None).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["total"], 1);
    assert_eq!(page["items"][0]["id"], run.to_string());
    assert!(page["items"][0]["created_by"].is_null());
    let path = format!("{base}/{run}?limit=1");
    let (status, detail) = call(&app, &token, "GET", &path, None).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["lines_total"], 1);
    assert_eq!(detail["lines"][0]["employee_id"], employee.to_string());
    assert_eq!(detail["calculation"]["total_net_won"], 2_700_000);
    assert_eq!(detail["calculation"]["calculated_lines"], 1);
    assert_eq!(detail["missing_bank_account_count"], 0);
    assert_eq!(detail["can_export"], false);
    assert_eq!(detail["scope_limited"], true);
    assert_eq!(detail["source_summary"], serde_json::json!({}));
    assert!(!detail.to_string().contains("Hidden"));
    let (_, none) = call(&app, &token, "GET", &format!("{path}&q=Moved"), None).await;
    assert_eq!(none["lines_total"], 0);
    assert_eq!(
        call(&app, &token, "GET", &format!("{base}/{outside}"), None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    // rls-arming: ok owner revokes a live fixture grant behind the same bearer.
    sqlx::query(
        "UPDATE access_grants SET status='REVOKED',revoked_at=now(),revoked_by=$2 WHERE id=$1",
    )
    .bind(grant)
    .bind(viewer.as_uuid())
    .execute(&h.pool)
    .await
    .unwrap();
    assert_eq!(
        call(&app, &token, "GET", &path, None).await.0,
        StatusCode::FORBIDDEN
    );
}
