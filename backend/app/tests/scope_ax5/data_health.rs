// SPDX-License-Identifier: LicenseRef-Proprietary
//! The data check offers to record exactly what the same account's write accepts: per detail and
//! person, for one workplace, for the whole tenant, for the ops account and on one's own record.
use std::collections::BTreeMap;

use super::*;

const PEOPLE: &str = "/api/v1/employees";

/// The write behind a detail, as the web sends it. The proofs a write asks for afterwards are left
/// out: a missing proof is another refusal than a missing right.
async fn write(reader: &Ctx, field: &str, person: &str, unit: &str) -> (StatusCode, Value) {
    let correct = |changes: Value| {
        json!({ "expected_updated_at": "2000-01-01T00:00:00Z", "reason_code": "",
                "changes": changes, "step_up": null })
    };
    let (method, path, body) = match field {
        "address" => (
            "PATCH",
            "",
            correct(
                json!({ "address": { "source": "MANUAL_UNVERIFIED", "road_addr_part1": "1 Main road", "si_nm": "Seoul", "sgg_nm": "Gangnam" } }),
            ),
        ),
        "job" => ("PATCH", "", correct(json!({ "job": "Clerk" }))),
        "rrn_missing" => ("PUT", "/rrn", json!({ "rrn": "" })),
        "bank_account_missing" => (
            "PUT",
            "/bank-account",
            json!({ "bank_code": "004", "bank_name": "Bank", "account_number": "12345678901", "holder_name": "Name" }),
        ),
        "contractEnd" => (
            "POST",
            "/lifecycle-events",
            json!({ "event_type": "CONTRACT_RENEWAL", "effective_date": support::today_kst(),
                    "contract_end_date": "2027-12-31", "comment": "renewed" }),
        ),
        "unplaced" => {
            let body = json!({ "event_type": "TRANSFER", "employee_ids": [person], "to_org_unit_id": unit,
                               "effective_date": support::today_kst(), "comment": "placed" });
            let path = format!("{PEOPLE}/lifecycle-events/bulk/preview");
            return reader.call("POST", &path, Some(body)).await;
        }
        other => panic!("no write for {other}"),
    };
    reader
        .call(method, &format!("{PEOPLE}/{person}{path}"), Some(body))
        .await
}

/// `field -> people it may be recorded for`, after trying each detail's write on each person listed.
async fn offered(who: &str, reader: &Ctx, unit: &str) -> BTreeMap<String, Vec<String>> {
    let (status, health) = reader
        .call("GET", "/api/v1/hr/people/data-health", None)
        .await;
    assert_eq!(status, StatusCode::OK, "{health}");
    let mut offered = BTreeMap::new();
    for row in health["work"]["rows"].as_array().unwrap() {
        let field = row["field"].as_str().unwrap();
        let ids = |key: &str| -> Vec<String> {
            serde_json::from_value(row[key].clone()).unwrap_or_default()
        };
        if [
            "address",
            "job",
            "rrn_missing",
            "bank_account_missing",
            "contractEnd",
            "unplaced",
        ]
        .contains(&field)
        {
            for person in ids("employee_ids") {
                let (status, answer) = write(reader, field, &person, unit).await;
                let denied = status == StatusCode::FORBIDDEN
                    && [
                        "forbidden",
                        "out_of_scope",
                        "scope_tenant_wide_only",
                        "own_record_forbidden",
                    ]
                    .contains(&code(&answer));
                assert_eq!(
                    ids("recordable_ids").contains(&person),
                    !denied,
                    "{who}: {field} of {person}: {status} {answer}"
                );
            }
        }
        offered.insert(field.to_owned(), ids("recordable_ids"));
    }
    offered
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_detail_is_offered_only_where_its_own_write_takes_it(pool: PgPool) {
    let mut w = world(pool).await;
    let mut tx = w.pool.begin().await.unwrap();
    // rls-arming: ok owner shapes the records before requests use console_rt.
    sqlx::raw_sql(
        "SET LOCAL session_replication_role = replica; \
         UPDATE employee_employment_profiles SET employment_type = 'CONTRACT', contract_end_date = NULL",
    )
    .execute(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let (a1, a2, b1) = (w.a1.clone(), w.a2.clone(), w.b1.clone());
    let (unit, site) = (w.dept_x.clone(), w.wp_a.clone());

    let here = w.holder("WORKPLACE", Some(&site)).await;
    let everywhere = w.holder("TENANT", None).await;
    let mine = w.holder("WORKPLACE", Some(&site)).await;
    sqlx::query("UPDATE users SET employee_id = $2::uuid WHERE id = $1")
        .bind(mine.user.as_uuid())
        .bind(&a1)
        .execute(&w.pool)
        .await
        .unwrap();

    let sorted = |ids: &[&String]| {
        let mut ids: Vec<String> = ids.iter().map(|id| (*id).clone()).collect();
        ids.sort();
        ids
    };
    let of = |offered: &BTreeMap<String, Vec<String>>, field: &str| {
        let mut ids = offered[field].clone();
        ids.sort();
        ids
    };
    let scoped = offered("one workplace", &here, &unit).await;
    assert_eq!(of(&scoped, "address"), sorted(&[&a1, &a2]));
    for tenant_wide in ["rrn_missing", "bank_account_missing", "unplaced"] {
        assert_eq!(of(&scoped, tenant_wide), sorted(&[]), "{tenant_wide}");
    }
    let own = offered("one workplace, own record", &mine, &unit).await;
    assert_eq!(of(&own, "address"), sorted(&[&a2]));
    let whole = offered("the tenant", &everywhere, &unit).await;
    for field in ["address", "rrn_missing"] {
        assert_eq!(of(&whole, field), sorted(&[&a1, &a2, &b1]), "{field}");
    }
    assert_eq!(of(&whole, "unplaced"), sorted(&[&a2]));
    let ops = offered("ops", &w.ops, &unit).await;
    assert_eq!(of(&ops, "bank_account_missing"), sorted(&[&a1, &a2, &b1]));
}
