// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The worker register of a past day: its order, the job and leaving reason of that day, and how far a reader's range goes.
mod support;
#[path = "statutory/world.rs"]
mod world;
use console_hr_adapter_postgres::statutory::{RegisterExport, RegisterPage};
use console_kernel_core::{BranchScope, OrgId};
use console_platform_authz::{
    Feature, Principal, Role,
    access::{NodeKind, ScopeGrant},
};
use serde_json::Value;
use sqlx::PgPool;
use std::collections::BTreeSet;
use support::principal;
use uuid::Uuid;
use world::{World, register, world};

/// Runs `sql` with the org, `id` and `values` bound, past the writers' own triggers.
async fn plant(pool: &PgPool, w: &World, sql: &'static str, id: Uuid, values: &[&str]) {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    let mut q = sqlx::query(sql).bind(w.tenant.org).bind(id);
    for value in values {
        q = q.bind(*value);
    }
    q.execute(tx.as_mut()).await.unwrap();
    tx.commit().await.unwrap();
}

/// One more person of the world's workplace; an empty `number` is none.
async fn colleague(pool: &PgPool, w: &World, number: &str) -> Uuid {
    let taken = Uuid::new_v4().to_string();
    let id = support::employee(pool, w.tenant.org, "Colleague", &taken, "ACTIVE").await;
    plant(
        pool,
        w,
        "UPDATE employees SET employee_number = NULLIF($3, ''), hire_on = '2026-09-01' WHERE org_id = $1 AND id = $2",
        id,
        &[number],
    )
    .await;
    let entity = w.entity.to_string();
    let site = w.site.to_string();
    plant(
        pool,
        w,
        "INSERT INTO employment_assignments (org_id,employee_id,legal_entity_id,workplace_id,valid_from,cause,command_id) \
         VALUES ($1,$2,$3::uuid,$4::uuid,'2026-09-01','MIGRATION',gen_random_uuid())",
        id,
        &[&entity, &site],
    )
    .await;
    id
}

async fn printed(w: &World, p: Principal) -> Value {
    let export = RegisterExport {
        format: "pdf".into(),
        export_purpose: Some("AUTHORITY_SUBMISSION".into()),
    };
    let file = w
        .tenant
        .hr
        .export_worker_register(p, register(w.site, "2026-09-02"), export)
        .await
        .unwrap();
    serde_json::from_slice(&file.bytes).unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_register_comes_by_employee_number_on_every_page_and_in_the_file(pool: PgPool) {
    let w = world(&pool).await;
    for number in ["10", "", "A-7", "2"] {
        colleague(&pool, &w, number).await;
    }
    let p = principal(w.tenant.org, w.user);
    let mut paged = Vec::new();
    let mut after = None;
    loop {
        let mut query = register(w.site, "2026-09-02");
        query.after = after;
        let page = w.tenant.hr.worker_register(p.clone(), query).await.unwrap();
        assert_eq!(page.total, 5);
        paged.extend(page.items.into_iter().map(|row| row.cells[0].clone()));
        after = page.next;
        if after.is_none() {
            break;
        }
    }
    // Digits by their value, then the others, and whoever has no number last.
    let (order, last) = paged.split_at(2);
    assert_eq!(order, ["2", "10"]);
    assert_eq!(last.last().unwrap(), "");
    assert_eq!(last.len(), 3);
    let numbers: Vec<_> = printed(&w, p).await["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["cells"][0].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(numbers, paged);
    let purpose: String =
        sqlx::query_scalar("SELECT export_purpose FROM excel_export_logs WHERE org_id = $1")
            .bind(w.tenant.org)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(purpose, "AUTHORITY_SUBMISSION");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_job_of_a_past_day_is_what_the_next_appointment_replaced(pool: PgPool) {
    let w = world(&pool).await;
    let job = |on: &'static str| {
        let (p, query) = (principal(w.tenant.org, w.user), register(w.site, on));
        let hr = &w.tenant.hr;
        async move { hr.worker_register(p, query).await.unwrap().items[0].cells[8].clone() }
    };
    let event = |kind: &'static str, on: &'static str, from_job: &'static str| {
        let (pool, w, user) = (&pool, &w, w.user.as_uuid().to_string());
        async move {
            plant(
                pool,
                w,
                "INSERT INTO employee_lifecycle_events (org_id,employee_id,event_type,effective_date,from_job,to_status,comment,created_by,state,contract_end_date) \
                 VALUES ($1,$2,$3,$4,NULLIF($5,''),'ACTIVE','x',$6::uuid,'APPLIED',CASE $3 WHEN 'CONTRACT_RENEWAL' THEN DATE '2027-09-10' END)",
                w.employee,
                &[kind, on, from_job, &user],
            )
            .await;
        }
    };
    // None of these changes the job, and none writes down what it was.
    for kind in [
        "TRANSFER",
        "PROMOTE",
        "CONTRACT_RENEWAL",
        "EMPLOYMENT_TYPE_CHANGE",
    ] {
        event(kind, "2026-09-10", "").await;
        assert_eq!(job("2026-09-02").await, "HR", "{kind}");
    }
    event("APPOINT", "2026-09-20", "Packing").await;
    for (on, held) in [
        ("2026-09-02", "Packing"),
        ("2026-09-19", "Packing"),
        ("2026-09-20", "HR"),
    ] {
        assert_eq!(job(on).await, held, "{on}");
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_leaving_reason_is_the_one_of_the_leaving_date_beside_it(pool: PgPool) {
    let w = world(&pool).await;
    let reason = || async {
        let (p, query) = (
            principal(w.tenant.org, w.user),
            register(w.site, "2026-09-15"),
        );
        let page: RegisterPage = w.tenant.hr.worker_register(p, query).await.unwrap();
        let cells = &page.items[0].cells;
        (cells[12].clone(), cells[14].clone())
    };
    let label = |code| {
        console_hr_domain::register::exit_reason_label(code)
            .unwrap()
            .to_owned()
    };
    let user = w.user.as_uuid().to_string();
    let case = "INSERT INTO employee_exit_cases (org_id,employee_id,effective_exit_date,exit_reason_code,site_manager_note,reported_by,status) \
                VALUES ($1,$2,$3::date,$4,'x',$5::uuid,'SUBMITTED')";
    plant(
        &pool,
        &w,
        "UPDATE employees SET employment_status = 'EXITED', exit_on = '2026-09-10', exit_date = '2026-09-10' WHERE org_id = $1 AND id = $2",
        w.employee,
        &[],
    )
    .await;
    // The case of an earlier employment, whichever of the two was reported last.
    plant(
        &pool,
        &w,
        case,
        w.employee,
        &["2026-03-31", "DISCIPLINARY_DISMISSAL", &user],
    )
    .await;
    assert_eq!(reason().await, ("2026-09-10".into(), String::new()));
    plant(
        &pool,
        &w,
        "INSERT INTO employee_register_facts (org_id,employee_id,exit_reason_code) VALUES ($1,$2,'CONTRACT_END')",
        w.employee,
        &[],
    )
    .await;
    assert_eq!(reason().await.1, label("CONTRACT_END"));
    plant(
        &pool,
        &w,
        case,
        w.employee,
        &["2026-09-10", "PERSONAL", &user],
    )
    .await;
    assert_eq!(reason().await.1, label("PERSONAL"));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_register_that_ends_at_a_department_says_so(pool: PgPool) {
    let w = world(&pool).await;
    let (above, below) = (Uuid::new_v4(), Uuid::new_v4());
    let (entity, site) = (w.entity.to_string(), w.site.to_string());
    for (unit, name, parent) in [
        (above, "Administration", String::new()),
        (below, "Payroll desk", above.to_string()),
    ] {
        plant(
            &pool,
            &w,
            "INSERT INTO org_units (org_id, id) VALUES ($1, $2)",
            unit,
            &[],
        )
        .await;
        plant(
            &pool,
            &w,
            "INSERT INTO org_unit_revisions (org_id,org_unit_id,version,command_id,actor_id,payload_digest,attributes,receipt) \
             VALUES ($1,$2,1,gen_random_uuid(),$5::uuid,decode(repeat('00',32),'hex'), \
               jsonb_strip_nulls(jsonb_build_object('name',$3::text,'kind','team','parent_id',NULLIF($4,''))),'{}')",
            unit,
            &[name, &parent, &w.user.as_uuid().to_string()],
        )
        .await;
    }
    plant(
        &pool,
        &w,
        "INSERT INTO org_unit_placements (org_id,org_unit_id,legal_entity_id,workplace_id,valid_from,change_mode,command_id) \
         VALUES ($1,$2,$3::uuid,$4::uuid,'2020-01-01','MIGRATION',gen_random_uuid())",
        above,
        &[&entity, &site],
    )
    .await;
    let other = colleague(&pool, &w, "7").await;
    let at = "UPDATE employees SET org_unit_id = $3::uuid WHERE org_id = $1 AND id = $2";
    plant(&pool, &w, at, other, &[&above.to_string()]).await;
    plant(&pool, &w, at, w.employee, &[&below.to_string()]).await;

    let holder = |held: [(Feature, NodeKind, Uuid); 2]| {
        Principal::new(
            w.user,
            OrgId::from_uuid(w.tenant.org),
            BTreeSet::from([Role::Member]),
            BranchScope::All,
        )
        .with_scope_grants(
            held.map(|(feature, kind, id)| ScopeGrant { feature, kind, id })
                .to_vec(),
        )
    };
    let (read, file) = (Feature::EmployeeDirectoryManage, Feature::ExcelDownload);
    let whole = holder([
        (read, NodeKind::Workplace, w.site),
        (file, NodeKind::Workplace, w.site),
    ]);
    let page = printed(&w, whole).await;
    assert_eq!(
        (page["total"].as_i64(), page.get("departments")),
        (Some(2), None)
    );

    let part = holder([
        (read, NodeKind::Department, above),
        (file, NodeKind::Department, below),
    ]);
    let query = register(w.site, "2026-09-02");
    let page = w
        .tenant
        .hr
        .worker_register(part.clone(), query)
        .await
        .unwrap();
    assert_eq!(
        (page.total, page.departments),
        (2, vec!["Administration".into()])
    );
    // The file reaches only as far as both rights do.
    let page = printed(&w, part.clone()).await;
    assert_eq!(page["total"], 1);
    assert_eq!(page["departments"], serde_json::json!(["Payroll desk"]));
    let export = RegisterExport {
        format: "xlsx".into(),
        export_purpose: Some("AUTHORITY_SUBMISSION".into()),
    };
    let book = w
        .tenant
        .hr
        .export_worker_register(part, register(w.site, "2026-09-02"), export)
        .await
        .unwrap();
    let book = console_platform_excel::umya_spreadsheet::reader::xlsx::read_reader(
        std::io::Cursor::new(book.bytes),
        true,
    )
    .unwrap();
    let title = book
        .sheet(0)
        .unwrap()
        .cell("A1")
        .unwrap()
        .value()
        .into_owned();
    let only = console_hr_domain::register::only_label(&["Payroll desk".into()]);
    assert!(title.ends_with(&only), "{title}");
}
