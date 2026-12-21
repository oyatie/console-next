// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use console_kernel_core::OrgId;
use serde_json::Value;
use sqlx::PgPool;
use time::Date;
use time::macros::date;
use uuid::Uuid;

pub const PERIOD_START: Date = date!(2026 - 06 - 01);
pub const PERIOD_END: Date = date!(2026 - 06 - 30);
pub const PAY_DATE: Date = date!(2026 - 06 - 25);

pub struct SeedContext {
    pub org: OrgId,
    pub actor: Uuid,
    pub legal_entity_id: Uuid,
    pub workplace_id: Uuid,
}

pub async fn seed_org_and_actor(pool: &PgPool, slug: &str) -> SeedContext {
    let org = OrgId::new();
    sqlx::query(
        "INSERT INTO organizations (id, slug, name) VALUES ($1, $2, $3) ON CONFLICT (id) DO NOTHING",
    )
    .bind(org.as_uuid())
    .bind(slug)
    .bind(slug)
    .execute(pool)
    .await
    .unwrap();

    let actor = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, display_name, roles, org_id) VALUES ($1, 'HR', $2, $3)")
        .bind(actor)
        .bind(["ADMIN"].as_slice())
        .bind(org.as_uuid())
        .execute(pool)
        .await
        .unwrap();

    SeedContext {
        org,
        actor,
        legal_entity_id: Uuid::new_v4(),
        workplace_id: Uuid::new_v4(),
    }
}

pub async fn seed_employee(pool: &PgPool, org: OrgId, number: &str, name: &str) -> Uuid {
    let emp_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO employees \
         (id, org_id, company, name, position, employee_number, hire_date, hire_on, \
          employment_status, source_filename, source_sheet, source_row, source_key) \
         VALUES ($1, $2, 'Acme', $3, 'Engineer', $4, '2025-01-01', '2025-01-01', \
                 'ACTIVE', 'seed.xlsx', 'S1', 1, $1::text)",
    )
    .bind(emp_id)
    .bind(org.as_uuid())
    .bind(name)
    .bind(number)
    .execute(pool)
    .await
    .unwrap();
    emp_id
}

pub async fn seed_run(pool: &PgPool, org: OrgId, label: &str, status: &str) -> Uuid {
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (org_id, id, needs_confirmation, created_change_mode) \
         VALUES ($1, gen_random_uuid(), true, 'MIGRATION') RETURNING id",
    )
    .bind(org.as_uuid())
    .fetch_one(pool)
    .await
    .unwrap();
    let pay_group: Uuid = sqlx::query_scalar(
        "INSERT INTO pay_groups \
         (org_id, id, legal_entity_id, name, pay_date_rule, base_period, variable_period, \
          proration, channel, sensitive, pay_basis_allowed) \
         VALUES ($1, gen_random_uuid(), $2, 'Pay ' || substr(gen_random_uuid()::text, 1, 8), \
                 '{\"day\":\"LAST_DAY\",\"month_offset\":0,\"non_business_day\":\"PREVIOUS\"}', \
                 '{\"start_day\":\"FIRST\",\"month_offset\":0}'::jsonb, \
                 '{\"start_day\":16,\"month_offset\":-1}', \
                 'CALENDAR_DAYS', 'ATTESTATION_ONLY', false, ARRAY['MONTHLY']) \
         RETURNING id",
    )
    .bind(org.as_uuid())
    .bind(entity)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query_scalar(
        "INSERT INTO payroll_draft_runs \
         (org_id, pay_group_id, kind, attribution_month, pay_date, period_start, period_end, \
          variable_period_start, variable_period_end, source_label, status) \
         VALUES ($1, $2, 'REGULAR', $3, $4, $3, $5, $3, $5, $6, $7) RETURNING id",
    )
    .bind(org.as_uuid())
    .bind(pay_group)
    .bind(PERIOD_START)
    .bind(PAY_DATE)
    .bind(PERIOD_END)
    .bind(label)
    .bind(status)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[allow(dead_code)]
pub async fn seed_import_row(pool: &PgPool, ctx: &SeedContext, canonical_row: Value) -> Uuid {
    let import_run = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO data_import_runs \
         (id, org_id, entity_type, source_filename, source_format, source_sha256, status, \
          pay_period_start, pay_period_end, mapping_profile, created_by) \
         VALUES ($1, $2, 'employee_hr', 'pay.xlsx', 'xlsx', repeat('a', 64), 'DRY_RUN', \
                 $3, $4, '{}'::jsonb, $5)",
    )
    .bind(import_run)
    .bind(ctx.org.as_uuid())
    .bind(PERIOD_START)
    .bind(PERIOD_END)
    .bind(ctx.actor)
    .execute(pool)
    .await
    .unwrap();

    let row_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO data_import_rows \
         (id, org_id, run_id, source_sheet, source_row, source_key, row_status, raw_row, canonical_row) \
         VALUES ($1, $2, $3, 'S1', 1, $1::text, 'CANDIDATE', '{}'::jsonb, $4)",
    )
    .bind(row_id)
    .bind(ctx.org.as_uuid())
    .bind(import_run)
    .bind(canonical_row)
    .execute(pool)
    .await
    .unwrap();
    row_id
}

pub async fn seed_line(
    pool: &PgPool,
    ctx: &SeedContext,
    run_id: Uuid,
    employee_id: Uuid,
    display_name: &str,
    gross_present: bool,
    import_row_ids: &[Uuid],
) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO payroll_draft_lines \
         (org_id, run_id, employee_id, employee_source_key, employee_display_name, \
          employee_company, gross_pay_source_present, nts_tax_row_status, \
          source_data_import_row_ids, legal_entity_id, workplace_id) \
         VALUES ($1, $2, $3, $3::text, $4, 'Acme', $5, 'VERIFIED_SOURCE_ROW', $6, $7, $8) \
         RETURNING id",
    )
    .bind(ctx.org.as_uuid())
    .bind(run_id)
    .bind(employee_id)
    .bind(display_name)
    .bind(gross_present)
    .bind(import_row_ids)
    .bind(ctx.legal_entity_id)
    .bind(ctx.workplace_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[allow(dead_code, clippy::too_many_arguments)]
pub async fn seed_contract(
    pool: &PgPool,
    ctx: &SeedContext,
    employee_id: Uuid,
    kind: &str,
    start_date: Date,
    end_date: Option<Date>,
    wage_won: i64,
    pay_unit: &str,
) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO employee_contracts \
         (org_id, employee_id, command_id, kind, start_date, end_date, wage_won, pay_unit, \
          weekly_minutes, created_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 2400, $9) RETURNING id",
    )
    .bind(ctx.org.as_uuid())
    .bind(employee_id)
    .bind(Uuid::new_v4())
    .bind(kind)
    .bind(start_date)
    .bind(end_date)
    .bind(wage_won)
    .bind(pay_unit)
    .bind(ctx.actor)
    .fetch_one(pool)
    .await
    .unwrap()
}
