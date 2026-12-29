// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Whoever decides a correction sees what it changes; everybody else, and everybody afterwards,
//! reads personal values masked. The access record stands before a full value is read, and every
//! request opened leaves one, whatever it holds.
mod support;

use console_hr_domain::profile::mask;
use console_platform_authz::{
    Feature,
    access::{NodeKind, ScopeGrant},
};
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use support::{SECOND, World, create, decide, principal, user, world};

const FIRST: &str = "1 First Road";
const NEXT: &str = "2 Second Road";

fn address(road: &str) -> Value {
    json!({
        "source": "MANUAL_UNVERIFIED", "road_addr_part1": road, "si_nm": "Seoul", "sgg_nm": "Gangnam-gu"
    })
}

/// The employee lives at the first address and asks for the next one.
async fn asked(w: &World, pool: &PgPool) -> (console_platform_authz::Principal, Uuid) {
    let change = create(
        "PROFILE_CORRECTION",
        "EMPLOYEE",
        w.in_a,
        json!({"changes": {"address": address(FIRST)}}),
    );
    let filed =
        w.hr.create_change_request(w.hr(w.hr_one), change)
            .await
            .unwrap();
    w.hr.decide_change_request(w.hr(w.hr_two), filed.id, decide("APPLY"), SECOND)
        .await
        .unwrap();
    let me = principal(w.org, user(pool, w.org, Some(w.in_a)).await);
    let own =
        serde_json::from_value(json!({"field": "address", "address": address(NEXT)})).unwrap();
    let request =
        w.hr.create_me_profile_change_request(me.clone(), own)
            .await
            .unwrap();
    (me, request.id)
}

/// The fields read in full so far, with the request each stands for.
async fn logged(pool: &PgPool) -> Vec<(Uuid, String, String)> {
    sqlx::query_as(
        "SELECT actor, after_snap->>'field', after_snap->>'change_request_id' FROM audit_events \
          WHERE action = 'employee.field_reveal' ORDER BY occurred_at",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn whoever_decides_sees_the_old_and_the_new_address_until_it_is_decided(pool: PgPool) {
    let w = world(&pool).await;
    let (_, request) = asked(&w, &pool).await;
    assert!(logged(&pool).await.is_empty());

    let seen =
        w.hr.change_request_values(w.hr(w.hr_one), request)
            .await
            .unwrap();
    let [change] = seen.changes.as_slice() else {
        panic!("one field was asked for")
    };
    assert_eq!(change.field, "address");
    let before = change.before.as_ref().unwrap();
    assert_eq!(before["road_addr_part1"], FIRST);
    assert_eq!(change.after["road_addr_part1"], NEXT);
    let entry = (w.hr_one, "ADDRESS".to_owned(), request.to_string());
    assert_eq!(logged(&pool).await, std::slice::from_ref(&entry));

    // The list never shows it, to the same person.
    let page =
        w.hr.list_change_requests(w.hr(w.hr_one), support::list(None))
            .await
            .unwrap();
    assert!(!serde_json::to_string(&page).unwrap().contains(NEXT));

    w.hr.decide_change_request(w.hr(w.hr_one), request, decide("APPLY"), SECOND)
        .await
        .unwrap();
    let after =
        w.hr.change_request_values(w.hr(w.hr_one), request)
            .await
            .unwrap();
    assert_eq!(after.changes[0].after, mask::address("", ""));
    assert!(after.changes[0].before.is_none());
    assert_eq!(logged(&pool).await, [entry]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_who_sees_the_request_but_does_not_decide_it_reads_it_masked(pool: PgPool) {
    let w = world(&pool).await;
    let (me, request) = asked(&w, &pool).await;
    // The employee who asked, and HR once the request is named to somebody else.
    let own = w.hr.change_request_values(me, request).await.unwrap();
    assert_eq!(own.changes[0].after, mask::address("", ""));
    assert!(own.changes[0].before.is_none());
    sqlx::query("UPDATE change_requests SET assignee_user_id = $2 WHERE id = $1")
        .bind(request)
        .bind(w.hr_two)
        .execute(&pool)
        .await
        .unwrap();
    let other =
        w.hr.change_request_values(w.hr(w.hr_one), request)
            .await
            .unwrap();
    assert_eq!(other.changes[0].after, mask::address("", ""));
    assert!(other.changes[0].before.is_none());
    // Outside their reach it does not exist.
    let refused =
        w.hr.change_request_values(w.admin(w.admin_b, w.branch_a), request)
            .await
            .unwrap_err();
    assert_eq!(refused.status, StatusCode::NOT_FOUND);
    assert!(logged(&pool).await.is_empty());
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_birth_date_and_the_phone_beside_it_are_shown_and_logged_each(pool: PgPool) {
    let w = world(&pool).await;
    let changes = json!({"changes": {"birth_date": "1990-01-02", "phone": "010-1234-0002"}});
    let request =
        w.hr.create_change_request(
            w.admin(w.admin_a, w.branch_a),
            create("PROFILE_CORRECTION", "EMPLOYEE", w.in_a, changes),
        )
        .await
        .unwrap();
    let seen =
        w.hr.change_request_values(w.hr(w.hr_one), request.id)
            .await
            .unwrap();
    let of = |field: &str| seen.changes.iter().find(|c| c.field == field).unwrap();
    assert_eq!(of("birth_date").after, "1990-01-02");
    assert_eq!(of("phone").after, "010-1234-0002");
    assert_eq!(of("phone").before, Some(Value::Null));
    assert_eq!(logged(&pool).await.len(), 2);
}

/// Reads of other requests in the last hour, as the log keeps them, the oldest first to leave it.
async fn opened_others(pool: &PgPool, w: &World, requests: i32) {
    sqlx::query(
        "INSERT INTO audit_events (org_id, actor, action, target_type, target_id, after_snap, trace_id, span_id, \
           occurred_at, created_at) \
         SELECT $1, $2, 'employee.field_reveal', 'employee', $3::text, \
                jsonb_build_object('field', 'ADDRESS', 'change_request_id', gen_random_uuid()), \
                repeat('0', 32), repeat('0', 16), at, at \
           FROM generate_series(1, $4) n, LATERAL (SELECT now() - interval '40 minutes' + n * interval '1 second' AS at) t",
    )
    .bind(w.org)
    .bind(w.hr_one)
    .bind(w.in_a)
    .bind(requests)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_request_counts_once_in_the_hour_and_past_the_limit_says_when(pool: PgPool) {
    let w = world(&pool).await;
    let (_, request) = asked(&w, &pool).await;
    let hr = w.hr(w.hr_one);
    opened_others(&pool, &w, 299).await;
    // The 300th, and that one again and again: going back costs nothing, and each time is logged.
    for _ in 0..3 {
        let seen =
            w.hr.change_request_values(hr.clone(), request)
                .await
                .unwrap();
        assert!(seen.readable_at.is_none());
        assert_eq!(seen.changes[0].after["road_addr_part1"], NEXT);
    }
    assert_eq!(logged(&pool).await.len(), 299 + 3);

    // The next one waits until the first of them is an hour old, masked and not logged.
    let phone = create(
        "PROFILE_CORRECTION",
        "EMPLOYEE",
        w.in_a,
        json!({"changes": {"phone": "010-1234-0002"}}),
    );
    let next =
        w.hr.create_change_request(w.hr(w.hr_two), phone)
            .await
            .unwrap();
    let seen =
        w.hr.change_request_values(hr.clone(), next.id)
            .await
            .unwrap();
    assert_eq!(seen.changes[0].after, mask::phone("010-1234-0002"));
    assert!(seen.changes[0].before.is_none());
    let minutes = (seen.readable_at.unwrap() - time::OffsetDateTime::now_utc()).whole_minutes();
    assert!((18..=20).contains(&minutes), "{minutes}");
    assert_eq!(logged(&pool).await.len(), 299 + 3);
    // Nor can they approve what they cannot read; declining it, and the request they opened, stay open to them.
    let blind =
        w.hr.decide_change_request(hr.clone(), next.id, decide("APPLY"), SECOND)
            .await
            .unwrap_err();
    assert_eq!(
        (blind.status, blind.code),
        (
            StatusCode::TOO_MANY_REQUESTS,
            "change_request_values_masked"
        )
    );
    // Whoever has not opened as many reads it.
    let other =
        w.hr.change_request_values(w.hr(w.hr_two), request)
            .await
            .unwrap();
    assert!(other.readable_at.is_none());
    for (id, decision, status) in [
        (request, "APPLY", "APPLIED"),
        (next.id, "DECLINE", "DECLINED"),
    ] {
        let decided =
            w.hr.decide_change_request(hr.clone(), id, decide(decision), SECOND)
                .await
                .unwrap();
        assert_eq!(decided.status, status);
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_read_is_logged_before_the_value(pool: PgPool) {
    let w = world(&pool).await;
    let (_, request) = asked(&w, &pool).await;
    // The record can no longer be read; that somebody asked for the value stands in the log.
    sqlx::query(
        "INSERT INTO employee_identity_resolutions (org_id, employee_id, verdict, \
           merged_into_employee_id, reason_code, resolved_by, step_up_assertion_id) \
         VALUES ($1, $2, 'SAME', $3, 'DUPLICATE', $4, gen_random_uuid())",
    )
    .bind(w.org)
    .bind(w.in_a)
    .bind(w.in_b)
    .bind(w.hr_two)
    .execute(&pool)
    .await
    .unwrap();
    let unread = w.hr.change_request_values(w.hr(w.hr_one), request).await;
    assert_eq!(unread.unwrap_err().code, "employee_merged");
    assert_eq!(logged(&pool).await.len(), 1);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn every_request_opened_stands_in_the_access_log(pool: PgPool) {
    let w = world(&pool).await;
    let (me, address) = asked(&w, &pool).await;
    let contact = json!([{"name": "New Contact", "relation": "SPOUSE", "phone": "+821087654321", "contact_notified": true}]);
    let changes = json!({"changes": {"emergency_contacts": contact}});
    let change = create("PROFILE_CORRECTION", "EMPLOYEE", w.in_a, changes);
    let contacts = w.hr.create_change_request(w.hr(w.hr_two), change);
    let contacts = contacts.await.unwrap().id;
    // The contacts' names and numbers, an address, and the employee's own question.
    let decider = w.hr(w.hr_one);
    let mut opened = Vec::new();
    for (reader, request) in [(&decider, contacts), (&decider, address), (&me, address)] {
        w.hr.change_request_values(reader.clone(), request)
            .await
            .unwrap();
        opened.push((*reader.user_id.as_uuid(), request.to_string()));
    }
    let log: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT actor, after_snap->>'change_request_id' FROM audit_events \
          WHERE action = 'employee.read' AND target_id = $1::text \
            AND after_snap->>'view' = 'change_request' ORDER BY occurred_at",
    )
    .bind(w.in_a)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(log, opened);
}

/// Somebody who manages the staff records of one department, `in_a`'s, and of nobody else.
async fn department_manager(pool: &PgPool, w: &World) -> console_platform_authz::Principal {
    let (unit, org, actor) = (Uuid::new_v4(), w.org, w.hr_two);
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT INTO org_units (org_id, id) VALUES ('{org}', '{unit}'); \
         INSERT INTO org_unit_revisions (org_id, org_unit_id, version, command_id, actor_id, payload_digest, attributes, receipt) \
         VALUES ('{org}', '{unit}', 1, gen_random_uuid(), '{actor}', decode(repeat('00', 32), 'hex'), \
           jsonb_build_object('name', 'One', 'kind', 'department', 'parent_id', NULL), '{{}}'); \
         SET session_replication_role = replica; \
         UPDATE employees SET org_unit_id = '{unit}', employment_status = 'EXITED' WHERE id = '{}'; \
         RESET session_replication_role;",
        w.in_a
    )))
    .execute(pool)
    .await
    .unwrap();
    let held = [
        Feature::EmployeeDirectoryManage,
        Feature::EmployeeDirectoryRead,
    ];
    let mut manager = principal(w.org, user(pool, w.org, None).await);
    manager.roles = [console_platform_authz::Role::Member].into();
    manager.with_scope_grants(
        held.map(|feature| ScopeGrant {
            feature,
            kind: NodeKind::Department,
            id: unit,
        })
        .to_vec(),
    )
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn what_the_register_keeps_for_the_whole_company_stays_there(pool: PgPool) {
    let w = world(&pool).await;
    let manager = department_manager(&pool, &w).await;
    let file = |reason: &str, note: &str| {
        let changes = json!({"changes": {"exit_reason": reason, "register_note": note, "phone": "010-1234-0002"}});
        w.hr.create_change_request(
            w.hr(w.hr_one),
            create("PROFILE_CORRECTION", "EMPLOYEE", w.in_a, changes),
        )
    };
    let first = file("DISCIPLINARY_DISMISSAL", "old note").await.unwrap();
    w.hr.decide_change_request(w.hr(w.hr_two), first.id, decide("APPLY"), SECOND)
        .await
        .unwrap();
    let request = file("CONTRACT_END", "new note").await.unwrap().id;
    let register = w.hr.register_facts(manager.clone(), w.in_a).await;
    assert_eq!(register.unwrap_err().code, "scope_tenant_wide_only");

    for (reader, whole_company) in [(manager, false), (w.hr(w.hr_two), true)] {
        let seen = w.hr.change_request_values(reader, request).await.unwrap();
        for change in seen.changes {
            let old = match change.field.as_str() {
                "exit_reason" => {
                    (change.after == "CONTRACT_END").then_some("DISCIPLINARY_DISMISSAL")
                }
                "register_note" => (change.after == "new note").then_some("old note"),
                // The card opens a phone number to the department's own manager as well.
                _ => {
                    assert_eq!(change.before, Some(json!("+821012340002")));
                    continue;
                }
            };
            let old = old.expect("the new value is there for everybody who decides");
            assert_eq!(
                change.before,
                whole_company.then(|| json!(old)),
                "{}",
                change.field
            );
        }
    }
}
