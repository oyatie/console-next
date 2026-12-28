#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! IMPORT lane, BW-19: duplicate candidates and their governed override,
//! distinct conflict codes, pending hire (PRE_HIRE) and rehire (REHIRE), on a
//! `console_rt` pool (the grants and RLS are part of what is proved).

mod branch;
#[path = "../emp_create/fixture.rs"]
mod fixture;
mod import;
mod import_apply;
mod import_fixture;
mod import_place;
mod placement;
mod register;
mod rehire;

use console_hr_adapter_postgres::HrError;
use console_hr_adapter_postgres::directory::create::register_in_tx;
use console_hr_adapter_postgres::directory::normalize::normalize_create_employee_request;
use console_hr_adapter_postgres::directory::types::{
    CreateEmployeeRequest, EmployeeCreateWarning, EmployeeDetailResponse,
};
use uuid::Uuid;

/// The registration transaction `POST /api/v1/employees` runs (minus the
/// audit row and the post-commit home-branch routing).
pub async fn register(
    f: &fixture::Fixture,
    body: CreateEmployeeRequest,
) -> Result<(EmployeeDetailResponse, Option<EmployeeCreateWarning>), HrError> {
    let request = normalize_create_employee_request(body)?;
    let org = f.principal.org_id;
    let mut tx = f.rt.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(org.as_uuid().to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    let (detail, _, warning) =
        register_in_tx(&mut tx, &f.principal, &request, Uuid::new_v4()).await?;
    tx.commit().await.unwrap();
    Ok((detail, warning))
}

/// `YYYY-MM-DD` of today (KST) plus `days`.
pub fn kst_day(days: i64) -> String {
    (console_hr_adapter_postgres::clock::today_kst() + time::Duration::days(days)).to_string()
}

/// The nightly runner starts a planned employment on its first day, with no acknowledgement on record: nobody was asked for one.
pub async fn starts_on_the_day(f: &fixture::Fixture, pool: &sqlx::PgPool, id: Uuid, day: &str) {
    let day = time::Date::parse(day, &time::format_description::well_known::Iso8601::DATE).unwrap();
    f.hr.apply_due(day).await.unwrap();
    let started: (String, String, bool) = sqlx::query_as(
        "SELECT e.employment_status, l.state, EXISTS (SELECT 1 FROM (SELECT value FROM jsonb_each(l.signoffs) \
           UNION ALL SELECT value FROM jsonb_each(l.scheduled_request->'signoffs')) ack WHERE ack.value = 'true'::jsonb) \
         FROM employees e JOIN employee_lifecycle_events l ON l.employee_id = e.id AND l.event_type = 'ONBOARD' \
           AND l.scheduled_request IS NOT NULL \
         WHERE e.id = $1",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(started, ("ACTIVE".into(), "APPLIED".into(), false));
}
