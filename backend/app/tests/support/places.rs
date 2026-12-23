// SPDX-License-Identifier: LicenseRef-Proprietary
//! People a scoped reader must never see: in another company, and at another workplace.
use http::StatusCode;
use serde_json::json;
use sqlx::PgPool;

use crate::support::{Ctx, ctx, employee_body, structure, tenant};

/// A workplace, the unit that stands for it and a person placed there.
pub type Place = (String, String, String);

async fn hired(admin: &Ctx, number: &str, branch: &str, unit: &str) -> String {
    let body = employee_body(number, branch, unit);
    let (status, made) = admin.call("POST", "/api/v1/employees", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    made["employee"]["id"].as_str().unwrap().to_owned()
}

/// Another company in the same database.
pub async fn other_tenant(pool: &PgPool) -> Place {
    let roles = &["SUPER_ADMIN"];
    let (org, admin) = tenant(pool, roles).await;
    let admin = ctx(pool, org, admin, roles, None).await;
    let (_, workplace, branch, unit) = structure(&admin).await;
    let person = hired(&admin, "Z-001", &branch, &unit).await;
    (workplace, unit, person)
}

/// Another workplace of the legal entity `entity`.
#[allow(dead_code)] // The scope suite builds its own.
pub async fn other_workplace(pool: &PgPool, admin: &Ctx, entity: &str) -> Place {
    let registration: String = sqlx::query_scalar(
        "SELECT id::text FROM business_registrations WHERE legal_entity_id = $1::uuid",
    )
    .bind(entity)
    .fetch_one(pool)
    .await
    .unwrap();
    let body = json!({
        "name": "Second plant", "registration_id": registration, "same_address_as_registration": true,
        "opened_on": "2021-01-04", "is_head_office": false, "kind_code": "BRANCH",
        "insurance": { "shortcut": "ALL_ESTABLISHED_NUMBERS_LATER" },
    });
    let path = format!("/api/v1/legal-entities/{entity}/workplaces");
    let (status, made) = admin.call("POST", &path, Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let id = |field: &str| made["record"][field].as_str().unwrap().to_owned();
    let (workplace, unit) = (id("id"), id("org_unit_id"));
    let person = hired(admin, "Y-001", &id("default_branch_id"), &unit).await;
    (workplace, unit, person)
}
