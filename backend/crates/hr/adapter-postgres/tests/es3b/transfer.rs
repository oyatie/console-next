//! E-S3b: SETUP records (decisions #26) and transfer through the employment assignment.

use serde_json::json;
use sqlx::PgPool;
use time::Duration;

use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn leave_and_transfers_are_setup_records_in_setup(pool: PgPool) {
    // decisions #26: migrating in must not dead-end on leave of absence or transfer.
    let f = fixture(pool, false).await;
    let leave = event(
        "LEAVE_OF_ABSENCE",
        &day(-3),
        json!({"leave_type": "PERSONAL", "expected_return_date": day(60)}),
    );
    let on_leave = f.record(leave).await.unwrap();
    assert_eq!(on_leave["to_status"], json!("ON_LEAVE"));
    assert_eq!(f.setup_records().await, 1, "audited as a setup record");
    // Undoable in SETUP: the rescind restores the head.
    f.rescind(&on_leave).await;
    let transfer = event("TRANSFER", &day(0), json!({"to_org_unit": "다른 팀"}));
    f.record(transfer).await.unwrap();
    assert_eq!(f.setup_records().await, 2);
    // Setting up the people themselves was never held: a PROMOTE records.
    let promote = event("PROMOTE", &day(0), json!({"to_position": "대리"}));
    f.record(promote).await.unwrap();
    assert_eq!(
        f.setup_records().await,
        2,
        "only phase-bound acts are badged"
    );
}

/// A name the legal entity was given ahead of its day reaches its people with the run of that day.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_name_dated_ahead_reaches_the_people_on_its_day(pool: PgPool) {
    let f = fixture(pool, true).await;
    let (entity, w) = f.entity(1).await;
    f.place(entity, w[0]).await;
    for (version, from, name) in [(1, HIRE, "Co"), (2, day(0).as_str(), "New Co")] {
        seed(&f.owner, f.org, format!(
            "INSERT INTO legal_entity_revisions (org_id,legal_entity_id,version,command_id,effective_from,name,change_mode,reason_code,payload_digest,settings_snapshot) \
             VALUES ('{}','{entity}',{version},gen_random_uuid(),'{from}','{name}','MIGRATION','TEST',sha256('x'::bytea),'{{}}')",
            f.org
        )).await;
    }
    let company = async || -> String {
        sqlx::query_scalar("SELECT company FROM employees WHERE id = $1")
            .bind(f.employee)
            .fetch_one(&f.owner)
            .await
            .unwrap()
    };
    assert_eq!(company().await, "Co");
    f.hr.apply_due(today()).await.unwrap();
    assert_eq!(company().await, "New Co");
}

/// The day's comparison gives a person the name of the legal entity they are placed at, whatever wrote another one; the
/// next day finds nothing. A company text of their own and the name of their time for someone who left stay.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_company_name_that_is_not_the_placements_is_right_after_the_job(pool: PgPool) {
    let f = fixture(pool, true).await;
    let (entity, w) = f.entity(1).await;
    let (other, _) = f.entity(1).await;
    f.place(entity, w[0]).await;
    for (of, version, from, name) in [
        (entity, 1, HIRE, "Old Co"),
        (entity, 2, day(-30).as_str(), "Co"),
        (other, 1, HIRE, "Other Co"),
    ] {
        seed(&f.owner, f.org, format!(
            "INSERT INTO legal_entity_revisions (org_id,legal_entity_id,version,command_id,effective_from,name,change_mode,reason_code,payload_digest,settings_snapshot) \
             VALUES ('{}','{of}',{version},gen_random_uuid(),'{from}','{name}','MIGRATION','TEST',sha256('x'::bytea),'{{}}')",
            f.org
        )).await;
    }
    let undecided = console_hr_domain::import::plan::ENTITY_UNDECIDED;
    let after_the_job = async |stored: &str| -> (u64, String) {
        sqlx::query("UPDATE employees SET company = $2 WHERE id = $1")
            .bind(f.employee)
            .bind(stored)
            .execute(&f.owner)
            .await
            .unwrap();
        let corrected = f.hr.compare_companies_with_placements().await;
        let company = sqlx::query_scalar("SELECT company FROM employees WHERE id = $1")
            .bind(f.employee)
            .fetch_one(&f.owner)
            .await
            .unwrap();
        (corrected, company)
    };
    for wrong in [undecided, "Old Co", "Other Co"] {
        assert_eq!(after_the_job(wrong).await, (1, "Co".to_owned()), "{wrong}");
    }
    for right in ["Co", "Chosen Co"] {
        assert_eq!(after_the_job(right).await, (0, right.to_owned()));
    }
    sqlx::query("UPDATE employees SET employment_status = 'EXITED', exit_on = $2::text::date, exit_date = $2 WHERE id = $1")
        .bind(f.employee)
        .bind(day(-60))
        .execute(&f.owner)
        .await
        .unwrap();
    assert_eq!(after_the_job("Old Co").await, (0, "Old Co".to_owned()));
    let told: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT after_snap FROM audit_events WHERE org_id = $1 AND action = 'employee.company_name.compare'",
    )
    .bind(f.org)
    .fetch_all(&f.owner)
    .await
    .unwrap();
    assert_eq!(
        told,
        vec![json!({ "put_right": 1, "employee_ids": [f.employee] }); 3],
        "only a finding is recorded"
    );
}

/// A transfer recorded while nobody had decided the legal entity, undone after it was: the person
/// keeps the name of where they work and never goes back to "undecided".
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_undone_transfer_never_makes_the_legal_entity_undecided_again(pool: PgPool) {
    let f = fixture(pool, false).await;
    let (entity, w) = f.entity(2).await;
    f.place(entity, w[0]).await;
    let company = async |to: &str| {
        sqlx::query("UPDATE employees SET company = $2 WHERE id = $1")
            .bind(f.employee)
            .bind(to)
            .execute(&f.owner)
            .await
            .unwrap();
    };
    company(console_hr_domain::import::plan::ENTITY_UNDECIDED).await;
    let moved = f
        .record(event(
            "TRANSFER",
            &day(-1),
            json!({"to_workplace_id": w[1]}),
        ))
        .await
        .unwrap();
    company("Hanbit Co").await;
    f.rescind(&moved).await;
    let kept: String = sqlx::query_scalar("SELECT company FROM employees WHERE id = $1")
        .bind(f.employee)
        .fetch_one(&f.owner)
        .await
        .unwrap();
    assert_eq!(kept, "Hanbit Co");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_transfer_to_another_workplace_splits_the_assignment_until_rescinded(pool: PgPool) {
    let f = fixture(pool, true).await;
    let (entity, w) = f.entity(2).await;
    f.place(entity, w[0]).await;
    let on = day(-3);
    let moved = f
        .record(event("TRANSFER", &on, json!({"to_workplace_id": w[1]})))
        .await
        .unwrap();
    assert_eq!(moved["to_workplace_id"], json!(w[1]));
    let cases =
        f.hr.employee_lifecycle_cases(f.principal.clone(), f.employee)
            .await
            .unwrap();
    let case = cases
        .iter()
        .find(|case| {
            Some(case.trigger_id.unwrap().to_string()) == moved["id"].as_str().map(str::to_owned)
        })
        .unwrap();
    // The register's workplace-change filings are drafts the vendor has not released: none is a to-do.
    assert!(
        case.items
            .iter()
            .all(|item| item.filing_kind.as_deref() != Some("CHANGE")),
        "a draft filing opens no statutory work"
    );
    assert_eq!(
        f.live().await,
        [
            (
                HIRE.to_owned(),
                Some(on.clone()),
                Some(w[0]),
                "HIRE".to_owned()
            ),
            (on.clone(), None, Some(w[1]), "TRANSFER".to_owned()),
        ]
    );
    // Asking for the workplace they are at, with no unit change, changes nothing.
    let again = event("TRANSFER", &day(-1), json!({"to_workplace_id": w[1]}));
    assert_eq!(
        f.record(again).await.unwrap_err(),
        (422, "lifecycle_noop".to_owned())
    );
    f.rescind(&moved).await;
    assert_eq!(
        f.live().await,
        [(HIRE.to_owned(), None, Some(w[0]), "HIRE".to_owned())]
    );
    // Moved again and rescinded again: still one row at the first workplace.
    let again = f
        .record(event("TRANSFER", &on, json!({"to_workplace_id": w[1]})))
        .await
        .unwrap();
    assert_eq!(f.live().await.len(), 2);
    f.rescind(&again).await;
    assert_eq!(
        f.live().await,
        [(HIRE.to_owned(), None, Some(w[0]), "HIRE".to_owned())]
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_move_on_the_day_the_placement_starts_is_a_correction(pool: PgPool) {
    let f = fixture(pool, true).await;
    let (entity, w) = f.entity(2).await;
    let on = day(-5);
    f.place_from(entity, w[0], &on).await;
    let moved = event("TRANSFER", &on, json!({"to_workplace_id": w[1]}));
    assert_eq!(
        f.record(moved).await.unwrap_err(),
        (409, "assignment_starts_on_move_date".to_owned())
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_unit_at_another_workplace_takes_the_employee_there_on_its_date(pool: PgPool) {
    let f = fixture(pool, true).await;
    let (entity, w) = f.entity(2).await;
    f.place(entity, w[0]).await;
    let unit = f.unit_at(entity, w[1]).await;
    let on = day(10);
    let scheduled = f
        .record(event("TRANSFER", &on, json!({"to_org_unit_id": unit})))
        .await
        .unwrap();
    assert_eq!(scheduled["state"], "SCHEDULED");
    assert_eq!(scheduled["to_workplace_id"], json!(w[1]));
    assert_eq!(f.live().await.len(), 1, "nothing moves before its date");
    // A named workplace that is not the unit's is refused.
    let mismatch = event(
        "TRANSFER",
        &day(11),
        json!({"to_org_unit_id": unit, "to_workplace_id": w[0]}),
    );
    assert_eq!(
        f.record(mismatch).await.unwrap_err(),
        (422, "org_unit_at_other_workplace".to_owned())
    );
    let target = today() + Duration::days(10);
    assert_eq!(f.hr.apply_due(target).await.unwrap(), 1);
    assert_eq!(
        f.live().await,
        [
            (
                HIRE.to_owned(),
                Some(on.clone()),
                Some(w[0]),
                "HIRE".to_owned()
            ),
            (on.clone(), None, Some(w[1]), "TRANSFER".to_owned()),
        ]
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn another_entity_is_a_group_transfer_and_an_unplaced_employee_is_refused(pool: PgPool) {
    let f = fixture(pool, true).await;
    let (entity, w) = f.entity(1).await;
    let (_, other) = f.entity(1).await;
    let named = event("TRANSFER", &day(-1), json!({"to_workplace_id": w[0]}));
    assert_eq!(
        f.record(named).await.unwrap_err(),
        (409, "employee_unassigned".to_owned())
    );
    f.place(entity, w[0]).await;
    let elsewhere = event("TRANSFER", &day(-1), json!({"to_workplace_id": other[0]}));
    assert_eq!(
        f.record(elsewhere).await.unwrap_err(),
        (422, "transfer_cross_entity".to_owned())
    );
    let renamed = event("TRANSFER", &day(-1), json!({"to_company": "다른 회사"}));
    assert_eq!(
        f.record(renamed).await.unwrap_err(),
        (409, "entity_change_needs_group_transfer".to_owned())
    );
    assert_eq!(f.live().await.len(), 1);
}
