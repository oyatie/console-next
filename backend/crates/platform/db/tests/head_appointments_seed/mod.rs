// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Legacy head state seeded as the owner: departments whose revisions name a head, and
//! workplaces whose `head_employee_id` does, with synthetic people.

use serde_json::Value;
use sqlx::PgPool;
use time::Date;
use uuid::Uuid;

pub struct Tenant {
    pub org: Uuid,
    pub actor: Uuid,
    pub entity: Uuid,
    pub people: [Uuid; 3],
}

pub fn date(s: &str) -> Date {
    Date::parse(s, time::macros::format_description!("[year]-[month]-[day]")).unwrap()
}

pub async fn today(pool: &PgPool) -> Date {
    sqlx::query_scalar("SELECT (now() AT TIME ZONE 'Asia/Seoul')::date")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// A tenant with its first admin, a legal entity and three people.
pub async fn tenant(pool: &PgPool, tag: &str) -> Tenant {
    let org = Uuid::new_v4();
    let actor = *console_platform_test_support::seed_org_and_super_admin(pool, org, tag)
        .await
        .as_uuid();
    let entity = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO legal_entities (org_id, id, needs_confirmation, created_change_mode) \
         VALUES ($1, $2, true, 'MIGRATION')",
    )
    .bind(org)
    .bind(entity)
    .execute(pool)
    .await
    .unwrap();
    let mut people = [Uuid::nil(); 3];
    for (n, id) in people.iter_mut().enumerate() {
        *id = sqlx::query_scalar(
            "INSERT INTO employees (org_id, company, name, source_filename, source_sheet, source_row, source_key) \
             VALUES ($1, 'Example Co', $2, 'roster.xlsx', 'Sheet1', $3, $4) RETURNING id",
        )
        .bind(org)
        .bind(format!("Person {n}"))
        .bind(i32::try_from(n).unwrap() + 2)
        .bind(format!("{tag}:{n}"))
        .fetch_one(pool)
        .await
        .unwrap();
    }
    Tenant {
        org,
        actor,
        entity,
        people,
    }
}

/// A department with one revision per `attributes`, in order (the last is current).
pub async fn unit(pool: &PgPool, t: &Tenant, attributes: &[Value]) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO org_units (org_id, id) VALUES ($1, $2)")
        .bind(t.org)
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    for (version, attrs) in (1_i64..).zip(attributes) {
        sqlx::query(
            "INSERT INTO org_unit_revisions \
             (org_id, org_unit_id, version, command_id, actor_id, payload_digest, attributes, receipt) \
             VALUES ($1, $2, $3, gen_random_uuid(), $4, decode(repeat('00', 32), 'hex'), $5, '{}'::jsonb)",
        )
        .bind(t.org)
        .bind(id)
        .bind(version)
        .bind(t.actor)
        .bind(attrs)
        .execute(pool)
        .await
        .unwrap();
    }
    id
}

/// A workplace whose legacy column names `head` since `since`, closed on `closed`, voided
/// when `voided`.
pub async fn workplace(
    pool: &PgPool,
    t: &Tenant,
    head: Option<Uuid>,
    since: Option<Date>,
    closed: Option<Date>,
    voided: bool,
) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO workplaces (org_id, legal_entity_id, needs_confirmation, created_change_mode, \
                                 head_employee_id, head_since, closed_on, voided_at, void_reason_code) \
         VALUES ($1, $2, true, 'MIGRATION', $3, $4, $5, CASE WHEN $6 THEN now() END, CASE WHEN $6 THEN 'MISTAKE' END) RETURNING id",
    )
    .bind(t.org)
    .bind(t.entity)
    .bind(head)
    .bind(since)
    .bind(closed)
    .bind(voided)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// One appointment row as the owner writes it, returning its id.
#[allow(clippy::too_many_arguments)] // one row's columns
pub async fn appointment(
    pool: &PgPool,
    t: &Tenant,
    target: (&str, Uuid),
    employee: Uuid,
    role: &str,
    from: Date,
    to: Option<Date>,
    superseded_by: Option<Uuid>,
) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO org_unit_head_appointments \
         (org_id, target_kind, target_id, employee_id, head_role, valid_from, valid_to, superseded_by) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(t.org)
    .bind(target.0)
    .bind(target.1)
    .bind(employee)
    .bind(role)
    .bind(from)
    .bind(to)
    .bind(superseded_by)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// (employee, role, valid_from, valid_to, superseded_by) of every row on one target, by start.
pub async fn rows(
    pool: &PgPool,
    target: Uuid,
) -> Vec<(Uuid, String, Date, Option<Date>, Option<Uuid>)> {
    sqlx::query_as(
        "SELECT employee_id, head_role, valid_from, valid_to, superseded_by \
         FROM org_unit_head_appointments WHERE target_id = $1 ORDER BY valid_from, created_at",
    )
    .bind(target)
    .fetch_all(pool)
    .await
    .unwrap()
}

/// Every appointment row as text, for comparing runs.
pub async fn table(pool: &PgPool) -> Vec<String> {
    sqlx::query_scalar("SELECT a::text FROM org_unit_head_appointments a ORDER BY id")
        .fetch_all(pool)
        .await
        .unwrap()
}

/// Rows whose tenant differs from their target's or their employee's.
pub async fn crossed_tenants(pool: &PgPool) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM org_unit_head_appointments a \
         LEFT JOIN employees e ON e.id = a.employee_id \
         LEFT JOIN org_units u ON a.target_kind = 'ORG_UNIT' AND u.id = a.target_id \
         LEFT JOIN workplaces w ON a.target_kind = 'WORKPLACE' AND w.id = a.target_id \
         WHERE e.org_id IS DISTINCT FROM a.org_id \
            OR COALESCE(u.org_id, w.org_id) IS DISTINCT FROM a.org_id",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}
