// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a test adds to the world it begins with, and counts there.
use sqlx::PgPool;
use uuid::Uuid;

use super::{World, seed};

/// Everybody's name is known, as it is for the people a company registers.
pub async fn name_everybody(pool: &PgPool) {
    let bind = "SELECT console_bind_employee_person(org_id, id) FROM employees";
    seed(pool, bind.into()).await;
}

/// As many more people at the workplace, employed since 2020 and without a schedule.
pub async fn add_people(w: &World, workplace: Uuid, unit: Option<Uuid>, count: usize) {
    let unit = unit.map_or("NULL".to_owned(), |id| format!("'{id}'"));
    seed(&w.owner, format!(
        "WITH added AS (INSERT INTO employees (id, org_id, company, name, position, source_filename, source_sheet, source_row, source_key, hire_date, hire_on, employee_number, org_unit_id, employment_status) \
         SELECT gen_random_uuid(), '{org}', 'Co', '일정대상' || n, '사원', 'console', 'console', n, 'more-' || n, '2020-01-02', '2020-01-02', 'M-' || n, {unit}, 'ACTIVE' \
         FROM (SELECT count(*) AS now FROM employees WHERE org_id = '{org}') held, generate_series(now + 1, now + {count}) n RETURNING id) \
         INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, valid_from, cause, actor_id, command_id) \
         SELECT '{org}', id, '{entity}', '{workplace}', '2020-01-02', 'HIRE', '{actor}', gen_random_uuid() FROM added;",
        org = w.org, entity = w.entity, actor = w.admin,
    )).await;
}

/// A second account that holds every right, of somebody who is not on the roster.
pub async fn second_holder(w: &World) -> Uuid {
    let id = Uuid::new_v4();
    seed(
        &w.owner,
        format!(
            "INSERT INTO users (id, org_id, display_name, roles, is_tenant_ops, principal_kind) \
         VALUES ('{id}', '{org}', 'Second Synthetic', ARRAY['SUPER_ADMIN'], true, 'OPERATIONS');",
            org = w.org,
        ),
    )
    .await;
    id
}

pub async fn rows(w: &World, table: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(&w.owner)
        .await
        .unwrap()
}
