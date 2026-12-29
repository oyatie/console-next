//! A dated assignment and the legal entity name in force, never an employee's
//! imported label, own payslip names.
use super::places::{LONG_AGO, assign, entity, workplace};
use super::seed::*;
use console_kernel_core::kr::synthetic;
use sqlx::PgPool;
use time::Date;
use time::macros::date;
use uuid::Uuid;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn payroll_uses_the_periods_exact_certificate_spelling(pool: PgPool) {
    let f = seed_org_and_run(&pool).await;
    let person = seed_employee(&pool, f.org, "registered-person", "김직원").await;
    let entity = Uuid::new_v4();
    let registration = Uuid::new_v4();
    sqlx::query("INSERT INTO legal_entities (org_id,id,biz_kind,created_change_mode) VALUES ($1,$2,'CORPORATION','MIGRATION')")
        .bind(f.org).bind(entity).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO business_registrations (org_id,id,legal_entity_id,brn,created_change_mode) VALUES ($1,$2,$3,$4,'MIGRATION')")
        .bind(f.org).bind(registration).bind(entity).bind(synthetic::brn(81, 2).replace('-', "")).execute(&pool).await.unwrap();
    for (version, on, name) in [
        (1, PERIOD_START, "주식회사 가나테크"),
        (2, date!(2030 - 01 - 01), "주식회사 미래"),
    ] {
        // The legal entity name has one stored source; the registration's own
        // column is a shadow nobody reads.
        sqlx::query("INSERT INTO legal_entity_revisions (org_id,legal_entity_id,version,command_id,effective_from,name,change_mode,reason_code,payload_digest,settings_snapshot) VALUES ($1,$2,$3,$4,$5,$6,'MIGRATION','CREATE',decode(repeat('00',32),'hex'),'{}')")
            .bind(f.org).bind(entity).bind(version).bind(Uuid::new_v4()).bind(on).bind(name).execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO business_registration_revisions (org_id,registration_id,version,command_id,effective_from,trade_name,opened_on,status,change_mode,reason_code,payload_digest,settings_snapshot) VALUES ($1,$2,$3,$4,$5,'GANATECH',$5,'CONTINUING','MIGRATION','CREATE',decode(repeat('00',32),'hex'),'{}')")
            .bind(f.org).bind(registration).bind(version).bind(Uuid::new_v4()).bind(on).execute(&pool).await.unwrap();
    }
    sqlx::query("INSERT INTO employment_assignments (org_id,employee_id,legal_entity_id,valid_from,cause,command_id) VALUES ($1,$2,$3,$4,'MIGRATION',$5)")
        .bind(f.org).bind(person).bind(entity).bind(PERIOD_START).bind(Uuid::new_v4()).execute(&pool).await.unwrap();
    seed_import(
        &pool,
        f.org,
        "APPLIED",
        "CANDIDATE",
        (PERIOD_START, PERIOD_END),
        "registered-person",
        attendance_row(),
    )
    .await;
    assert_eq!(materialise(&pool, &f).await, 1);
    let printed: String =
        sqlx::query_scalar("SELECT employee_company FROM payroll_draft_lines WHERE run_id = $1")
            .bind(f.run)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(printed, "주식회사 가나테크");
}

/// The company one person's line prints when their legal entity has no registration
/// certificate and was recorded under `names`, each from its day on and for its reason.
async fn printed(pool: &PgPool, names: &[(Date, &str, &str)]) -> String {
    let f = seed_org_and_run(pool).await;
    let company = entity(pool, f.org).await;
    for (version, (on, name, reason)) in (1..).zip(names) {
        sqlx::query("INSERT INTO legal_entity_revisions (org_id,legal_entity_id,version,command_id,effective_from,name,change_mode,reason_code,payload_digest,settings_snapshot) VALUES ($1,$2,$3,gen_random_uuid(),$4,$5,'MIGRATION',$6,decode(repeat('00',32),'hex'),'{}')")
            .bind(f.org).bind(company).bind(version).bind(on).bind(name).bind(reason).execute(pool).await.unwrap();
    }
    let site = workplace(pool, f.org, company).await;
    let person = seed_employee(pool, f.org, "emp-1", "emp-1").await;
    assign(pool, f.org, person, Some((company, site)), (LONG_AGO, None)).await;
    let period = (PERIOD_START, PERIOD_END);
    let row = attendance_row();
    seed_import(pool, f.org, "APPLIED", "CANDIDATE", period, "emp-1", row).await;
    assert_eq!(materialise(pool, &f).await, 1);
    sqlx::query_scalar("SELECT employee_company FROM payroll_draft_lines WHERE run_id = $1")
        .bind(f.run)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_company_without_a_confirmed_certificate_is_named(pool: PgPool) {
    let names = [
        (LONG_AGO, "Before", "CREATE"),
        (PERIOD_START, "In force", "CHANGE"),
    ];
    assert_eq!(printed(&pool, &names).await, "In force");
}

/// A company set up in January pays December: its record starts on the day it was made.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_company_recorded_after_the_period_goes_by_its_first_name(pool: PgPool) {
    let names = [
        (date!(2026 - 07 - 04), "First", "CREATE"),
        (date!(2026 - 08 - 01), "Renamed", "CHANGE"),
    ];
    assert_eq!(printed(&pool, &names).await, "First");
}

/// An imported name put right when the certificate was entered was wrong in the period too.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_name_put_right_after_the_period_is_printed_as_corrected(pool: PgPool) {
    let entered = date!(2026 - 07 - 06);
    let mut names = vec![
        (LONG_AGO, "Imported", "CREATE"),
        (entered, "Imported", "VAT_UNIT_DERIVED"),
        (entered, "Corrected", "CORRECTION"),
    ];
    assert_eq!(printed(&pool, &names).await, "Corrected");
    // A later change of name, itself put right, does not reach back over that.
    names.push((date!(2026 - 08 - 01), "Renamed", "CHANGE"));
    names.push((date!(2026 - 08 - 01), "Renamed Ltd", "CORRECTION"));
    assert_eq!(printed(&pool, &names).await, "Corrected");
    names[2].2 = "CERT_ERROR_CORRECTION";
    assert_eq!(printed(&pool, &names[..3]).await, "Corrected");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_name_changed_from_a_day_after_the_period_does_not_reach_back(pool: PgPool) {
    for reason in ["CHANGE", "CERT_CHANGE_REPORT"] {
        let names = [
            (LONG_AGO, "Before", "CREATE"),
            (date!(2026 - 08 - 01), "After", reason),
        ];
        assert_eq!(printed(&pool, &names).await, "Before", "{reason}");
    }
}
