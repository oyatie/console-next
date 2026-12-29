// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whose leave an approver meets as people move, leave, or hold a second account.
use crate::world::*;
use console_kernel_core::OrgId;
use http::StatusCode;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_who_moved_or_left_follows_their_current_place(owner: PgPool) {
    let w = world(owner).await;
    let unit: Uuid = one(&w.owner, "SELECT org_unit_id FROM org_unit_revisions WHERE org_id = $1 AND attributes->>'name' = 'Sales'").await;
    let id = w
        .request(&w.requester, "2026-07-06", "2026-07-06", None)
        .await;
    let sales = w.approver("sales", &Scope::Unit(unit)).await;
    place_units(&w.owner).await;
    assert!(w.pending(&sales).await.is_empty());
    sqlx::query("UPDATE employees SET org_unit_id = $1 WHERE name = 'Requester'")
        .bind(unit)
        .execute(&w.owner)
        .await
        .unwrap();
    assert_eq!(
        w.pending(&sales).await,
        std::slice::from_ref(&id),
        "moved in"
    );

    // Leave after the last day of work waits on nobody.
    set(&w.owner, "UPDATE employees SET employment_status = 'EXITED', exit_on = '2026-07-03', exit_date = '2026-07-03' WHERE org_id = $1 AND name = 'Requester'").await;
    assert!(w.pending(&sales).await.is_empty());
    assert!(w.pending(&w.lead).await.is_empty());
    assert_eq!(w.open(&w.lead, &id).await["my_actions"]["kind"], "none");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn leave_past_the_last_day_of_work_is_decided_for_the_days_before_it(owner: PgPool) {
    let w = world(owner).await;
    let id = w
        .request(&w.requester, "2026-07-08", "2026-07-13", None)
        .await;
    assert_eq!(
        w.open(&w.lead, &id).await["leave"]["charge_units"],
        "4.000000"
    );
    set(&w.owner, "UPDATE employees SET employment_status = 'EXITED', exit_on = '2026-07-10', exit_date = '2026-07-10' WHERE org_id = $1 AND name = 'Requester'").await;
    assert_eq!(w.pending(&w.lead).await, std::slice::from_ref(&id));
    // Closing the month names it too.
    let branch: Uuid = one(&w.owner, "SELECT id FROM branches WHERE org_id = $1").await;
    let month = json!({ "month": "2026-07", "branch_scope": branch, "attest": false });
    let (status, live) = w
        .call(
            &w.lead,
            "POST",
            "/api/v1/attendance/closes/preflight",
            Some(month),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{live}");
    assert_eq!(
        live["undecided_leave"][0]["start_date"], "2026-07-08",
        "{live}"
    );
    let seen = w.open(&w.lead, &id).await;
    let days = seen["leave"]["days"].as_array().unwrap();
    assert_eq!(
        (
            &seen["leave"]["charge_units"],
            &days[2]["charge_units"],
            &days[5]["charge_units"],
            &days[5]["day_off"]
        ),
        (
            &json!("3.000000"),
            &json!("1.000000"),
            &json!("0.000000"),
            &json!("other")
        ),
        "{seen}"
    );
    let (status, receipt) = w.decide(&w.lead, &id, &seen, "APPROVE", "").await;
    assert_eq!(status, StatusCode::OK, "{receipt}");
    assert_eq!(w.status(&id).await, ("approved".into(), 3));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_approver_never_meets_leave_of_their_own_second_account(owner: PgPool) {
    let w = world(owner).await;
    let id = w
        .request(&w.requester, "2026-07-06", "2026-07-06", None)
        .await;
    let other = w.approver("second account", &Scope::Tenant).await;
    assert_eq!(w.pending(&other).await, std::slice::from_ref(&id));
    let accounts: Vec<(Uuid, Option<Uuid>, String)> = sqlx::query_as(
        "SELECT id, person_id, display_name FROM users WHERE org_id = $1 AND display_name IN ('Requester', 'second account')",
    )
    .bind(OrgId::one().as_uuid())
    .fetch_all(&w.owner)
    .await
    .unwrap();
    let of = |name: &str| accounts.iter().find(|a| a.2 == name).unwrap();
    crate::people::bind_user_to_person(
        &w.owner,
        console_kernel_core::UserId::from_uuid(of("second account").0),
        of("Requester").1.unwrap(),
    )
    .await;

    assert!(w.pending(&other).await.is_empty());
    let (_, home) = w.call(&other, "GET", "/api/v1/me/action-inbox", None).await;
    assert!(!home.to_string().contains("leave_request"), "{home}");
    let seen = w.open(&other, &id).await;
    assert_eq!(seen["decision_refusal"], "leave_decide_requester_forbidden");
    let (status, body) = w.decide(&other, &id, &seen, "APPROVE", "").await;
    assert_eq!(
        (status, code(&body)),
        (StatusCode::CONFLICT, "leave_decide_requester_forbidden")
    );
    assert_eq!(w.status(&id).await, ("pending".into(), 0));
}

/// Whom each account belongs to is looked up only for what still waits: an approver keeps years of
/// decided requests.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_decided_request_costs_no_identity_lookup(owner: PgPool) {
    let w = world(owner).await;
    let done = w
        .request(&w.teammate, "2026-07-06", "2026-07-06", None)
        .await;
    let (status, receipt) = w
        .decide(&w.lead, &done, &w.open(&w.lead, &done).await, "APPROVE", "")
        .await;
    assert_eq!(status, StatusCode::OK, "{receipt}");
    let id = w
        .request(&w.requester, "2026-07-06", "2026-07-06", None)
        .await;
    sqlx::raw_sql(
        "ALTER FUNCTION console_decision_people(uuid, uuid, uuid) RENAME TO decision_people_before; \
         CREATE FUNCTION console_decision_people(p_org uuid, p_maker uuid, p_checker uuid) \
         RETURNS TABLE(maker_person uuid, checker_person uuid) LANGUAGE plpgsql SECURITY DEFINER ROWS 1 \
         SET search_path = pg_catalog AS $$ BEGIN \
           IF EXISTS (SELECT 1 FROM public.users u WHERE u.id = p_maker AND u.display_name = 'Teammate') THEN \
             RAISE EXCEPTION 'looked up a decided request'; END IF; \
           RETURN QUERY SELECT * FROM public.decision_people_before(p_org, p_maker, p_checker); END $$; \
         GRANT EXECUTE ON FUNCTION console_decision_people(uuid, uuid, uuid) TO console_rt",
    )
    .execute(&w.owner)
    .await
    .unwrap();
    for kind in ["pending", "completed"] {
        let uri = format!("/api/v1/approvals?box={kind}&source=leave");
        let (status, page) = w.call(&w.lead, "GET", &uri, None).await;
        assert_eq!(
            (
                status,
                &page["counts"]["pending"],
                &page["counts"]["completed"]
            ),
            (StatusCode::OK, &json!(1), &json!(1)),
            "{page}"
        );
        assert_eq!(
            page["items"][0]["id"],
            json!(if kind == "pending" { &id } else { &done })
        );
    }
    let (status, home) = w
        .call(&w.lead, "GET", "/api/v1/me/action-inbox", None)
        .await;
    assert_eq!(status, StatusCode::OK, "{home}");
    assert!(home.to_string().contains("leave_request"), "{home}");
}
