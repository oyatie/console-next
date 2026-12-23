// SPDX-License-Identifier: LicenseRef-Proprietary
//! Leave of a person who moved to another workplace: who decides it, and which close it waits for.
use crate::{people, world::*};
use console_kernel_core::{BranchId, OrgId, UserId};
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// A second workplace, the Annex, and the requester placed there from 1 July 2026.
pub(crate) const TRANSFER: [&str; 4] = [
    "INSERT INTO branches (org_id, id, region_id, name) SELECT org_id, gen_random_uuid(), region_id, 'Annex' FROM branches WHERE org_id = $1",
    "INSERT INTO workplaces (org_id, id, legal_entity_id, default_branch_id, needs_confirmation, created_change_mode) \
     SELECT w.org_id, gen_random_uuid(), w.legal_entity_id, b.id, true, 'MIGRATION' FROM workplaces w JOIN branches b ON b.org_id = w.org_id AND b.name = 'Annex' WHERE w.org_id = $1",
    "UPDATE employment_assignments a SET valid_to = '2026-07-01' FROM employees e WHERE a.org_id = $1 AND e.id = a.employee_id AND e.name = 'Requester'",
    "INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, valid_from, cause, actor_id, command_id) \
     SELECT a.org_id, a.employee_id, a.legal_entity_id, w.id, '2026-07-01', 'TRANSFER', a.actor_id, gen_random_uuid() \
       FROM employment_assignments a JOIN employees e ON e.id = a.employee_id AND e.name = 'Requester' \
       JOIN branches b ON b.org_id = a.org_id AND b.name = 'Annex' JOIN workplaces w ON w.default_branch_id = b.id WHERE a.org_id = $1",
];

/// The Annex closes July.
const CLOSE_ANNEX: &str = "INSERT INTO attendance_month_closes (org_id, branch_id, month, checks, attested_by) \
     SELECT b.org_id, b.id, '2026-07-01', '{}', u.id FROM branches b JOIN users u ON u.org_id = b.org_id AND u.display_name = 'TeamLead' \
      WHERE b.org_id = $1 AND b.name = 'Annex'";

/// An administrator of one branch, linked to a person of their own.
async fn administrator(w: &World, branch: Uuid) -> String {
    let user = UserId::new();
    for sql in [
        "INSERT INTO users (org_id, id, display_name, roles) SELECT $1, $2, 'Admin ' || name, '{ADMIN}' FROM branches WHERE id = $3",
        "INSERT INTO user_branches (org_id, user_id, branch_id) VALUES ($1, $2, $3)",
    ] {
        sqlx::query(sql)
            .bind(OrgId::one().as_uuid())
            .bind(user.as_uuid())
            .bind(branch)
            .execute(&w.owner)
            .await
            .unwrap();
    }
    people::bind_user_to_distinct_person(&w.owner, user).await;
    token(
        &w.owner,
        &w.keys,
        user,
        "ADMIN",
        vec![BranchId::from_uuid(branch)],
    )
    .await
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_branch_a_request_went_to_says_who_decides_it(owner: PgPool) {
    let w = world(owner).await;
    let hq: Uuid = one(&w.owner, "SELECT id FROM branches WHERE org_id = $1").await;
    let id = w.request(&w.lead, "2026-07-06", "2026-07-06", None).await;
    for sql in TRANSFER {
        sqlx::query(sqlx::AssertSqlSafe(
            sql.replace("'Requester'", "'TeamLead'"),
        ))
        .bind(OrgId::one().as_uuid())
        .execute(&w.owner)
        .await
        .unwrap();
    }
    let annex: Uuid = one(
        &w.owner,
        "SELECT id FROM branches WHERE org_id = $1 AND name = 'Annex'",
    )
    .await;
    // The transfer took effect: the lead now belongs to the Annex, which only the leave commands write.
    let mut tx = w.owner.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1::text, true)")
        .bind(OrgId::one().as_uuid())
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("SET LOCAL ROLE console_leave_definer")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE employees SET home_branch_id = $1 WHERE name = 'TeamLead'")
        .bind(annex)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // The Annex administrator does not meet the request, so the lead is still its only approver.
    let there = administrator(&w, annex).await;
    assert!(w.pending(&there).await.is_empty());
    let seen = w.open(&w.lead, &id).await;
    assert!(seen["my_actions"]["sole_holder"].is_object(), "{seen}");

    // One who does meet it ends that.
    let here = administrator(&w, hq).await;
    assert_eq!(w.pending(&here).await, std::slice::from_ref(&id));
    let seen = w.open(&w.lead, &id).await;
    assert_eq!(
        (&seen["my_actions"]["kind"], &seen["decision_refusal"]),
        (&json!("none"), &json!("leave_decide_requester_forbidden")),
        "{seen}"
    );
}

/// How many undecided requests a July close of `branch` would find, and whose it names.
async fn undecided(w: &World, token: &str, branch: Uuid) -> (Value, usize) {
    let month = json!({ "month": "2026-07", "branch_scope": branch });
    let path = "/api/v1/attendance/closes/preflight";
    let (status, found) = w.call(token, "POST", path, Some(month)).await;
    assert_eq!(status, StatusCode::OK, "{found}");
    let count = found["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|check| check["key"] == "pending_leave")
        .unwrap()["note"]
        .clone();
    (count, found["undecided_leave"].as_array().unwrap().len())
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_close_waits_for_the_leave_of_whoever_works_there_that_day(owner: PgPool) {
    let w = world(owner).await;
    let hq: Uuid = one(&w.owner, "SELECT id FROM branches WHERE org_id = $1").await;
    let id = w
        .request(&w.requester, "2026-07-06", "2026-07-06", None)
        .await;
    // Another one, of days before and after the move.
    let across = w
        .request(&w.requester, "2026-06-30", "2026-07-01", None)
        .await;
    for sql in TRANSFER {
        set(&w.owner, sql).await;
    }
    let annex: Uuid = one(
        &w.owner,
        "SELECT id FROM branches WHERE org_id = $1 AND name = 'Annex'",
    )
    .await;
    let there = administrator(&w, annex).await;
    assert_eq!(undecided(&w, &there, annex).await, (json!("2"), 2));
    assert_eq!(undecided(&w, &w.lead, hq).await, (json!("0"), 0));

    // Closed over all the same, each can still be sent back; leave the person has is not rejected.
    set(&w.owner, CLOSE_ANNEX).await;
    for id in [&id, &across] {
        let seen = w.open(&w.lead, id).await;
        assert_eq!(
            (&seen["decision_refusal"], &seen["my_actions"]["send_back"]),
            (&json!("leave_period_closed"), &json!({ "reject": false })),
            "{seen}"
        );
        for decision in ["APPROVE", "REJECT"] {
            let (status, body) = w.decide(&w.lead, id, &seen, decision, "Closed").await;
            assert_eq!(
                (status, code(&body)),
                (StatusCode::CONFLICT, "leave_period_closed"),
                "{decision}"
            );
        }
        let (status, receipt) = w.decide(&w.lead, id, &seen, "RETURN", "Closed").await;
        assert_eq!(status, StatusCode::OK, "{receipt}");
        assert_eq!(w.status(id).await, ("returned".into(), 0));
    }
}
