// SPDX-License-Identifier: LicenseRef-Proprietary
//! A whole company's missing details in one read, each row listing a bounded number of people.
use super::{Step, managed, read, rows};
use sqlx::PgPool;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn two_thousand_people_are_read_at_once_and_listed_in_bounds(pool: PgPool) {
    let w = managed(&pool).await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role=replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query("INSERT INTO employees (org_id,company,name,employee_number,employment_status,source_filename,source_sheet,source_row,source_key,raw_row,source_metadata,hire_date,hire_on) SELECT $1,'Test','Worker '||n,'S-'||n,'ACTIVE','test.xlsx','Sheet',n,'scale-'||n,'{}','{}','2026-09-01','2026-09-01' FROM generate_series(1,2000) n")
        .bind(w.tenant.org).execute(tx.as_mut()).await.unwrap();
    sqlx::query("INSERT INTO employment_assignments (org_id,employee_id,legal_entity_id,workplace_id,valid_from,cause,command_id) SELECT $1,id,$2,$3,'2026-09-01','MIGRATION',gen_random_uuid() FROM employees WHERE org_id=$1 AND source_key LIKE 'scale-%'")
        .bind(w.tenant.org).bind(w.entity).bind(w.site).execute(tx.as_mut()).await.unwrap();
    sqlx::query("INSERT INTO employee_lifecycle_events (org_id,employee_id,event_type,to_status,effective_date,comment,created_by,state) SELECT $1,id,'ONBOARD','ACTIVE','2026-09-01','hire',$2,'APPLIED' FROM employees WHERE org_id=$1 AND source_key LIKE 'scale-%'")
        .bind(w.tenant.org).bind(w.user.as_uuid()).execute(tx.as_mut()).await.unwrap();
    tx.commit().await.unwrap();
    // The server's own analyze follows a bulk load; the test does not wait for it.
    sqlx::query("ANALYZE").execute(&pool).await.unwrap();
    let started = std::time::Instant::now();
    let work = read(&w, &w.tenant.hr, serde_json::json!({})).await;
    println!("data health for 2,001 people: {:?}", started.elapsed());
    let number = work.rows.iter().find(|r| r.field == "rrn_missing").unwrap();
    assert_eq!((number.step, number.people_count), (Step::Enrolment, 2001));
    assert!(work.rows.iter().all(|r| r.employee_ids.len() == 50));
    assert!(work.rows.len() < 20, "{:?}", rows(&work));
    assert_eq!((work.dated, work.places[0].people), (2001, 2001));
}
