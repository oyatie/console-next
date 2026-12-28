// SPDX-License-Identifier: LicenseRef-Proprietary
//! Every roster column a client sends has a home: nationality, residence status, first
//! hire date, annual-leave base date and settlement basis, work arrangement, numbered
//! qualification columns, the severance interim-settlement date, and the staged home
//! address, personal email and note land on the person with a ledger row each; a cell the
//! record contradicts is held, never refusing the row; a re-import changes what differs
//! and its rollback puts it back. The staged three never sit in the run's rows or its
//! plan, and nothing of them outlives the apply or the staged-identity TTL.

use serde_json::{Value, json};
use sqlx::PgPool;

use crate::harness::importer;
use crate::roster_sheet::{by_number, facts, run, staged};
use crate::roster_staged_ttl::{address_rows, kept, ledger_rows};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn roster_facts_land_on_the_person_and_a_rollback_puts_them_back(pool: PgPool) {
    let i = importer(pool).await;
    let first: &[&str] = &[
        "F-1|Van Nguyen|2024-03-04|Vietnam|E-9|2019-03-02|2024-03-04|FISCAL_YEAR|ROTATION|Forklift operator|Welder|Prefers nights|2023-12-31|Van@Example.com|Seoul Gangnam-gu Teheran-ro 1|Welding 2015-2018",
        "F-2|Summer Kim|2024-03-04|South Korea|E-9|2030-01-01|||Five days|||||||",
    ];
    let (run1, plan) = run(&i, first).await;
    let by = |number: &str| {
        plan.rows
            .iter()
            .find(|r| r.employee_number.as_deref() == Some(number))
            .unwrap()
    };
    let foreign = serde_json::to_value(by("F-1")).unwrap();
    assert_eq!(foreign["outcome"], "insert", "{foreign}");
    // The eight roster facts and the note, served live to a caller who reads it.
    assert_eq!(foreign["facts"].as_array().unwrap().len(), 9, "{foreign}");
    assert_eq!(
        foreign["facts"].as_array().unwrap().last().unwrap(),
        &json!({"field": "register_note", "from": null, "to": "Prefers nights"})
    );
    assert_eq!(
        foreign["staged_facts"],
        json!(["address", "personal_email", "register_note"]),
        "{foreign}"
    );
    assert_eq!(staged(&i).await, 3, "the three staged until the apply");
    let korean = serde_json::to_value(by("F-2")).unwrap();
    assert_eq!(
        korean["outcome"], "insert",
        "a held fact never refuses the row: {korean}"
    );
    assert_eq!(
        korean["facts_unread"],
        json!(["first_hire_date", "residence_status", "work_arrangement"]),
        "{korean}"
    );
    i.apply(run1, &plan.dry_run_digest).await.unwrap();
    assert_eq!(
        facts(&i, "F-1").await,
        json!({
            "nationality": "VN", "residence_status": "E-9", "first_hire_date": "2019-03-02",
            "leave_base_date": "2024-03-04", "leave_settlement_basis": "FISCAL_YEAR",
            "work_arrangement": "ROTATION", "qualifications": ["Forklift operator", "Welder"],
            "severance_interim_date": "2023-12-31", "register_note": "Prefers nights",
            "personal_email": "Van@example.com",
            "address": {"source": "MANUAL_UNVERIFIED", "road_addr_part1": "Seoul Gangnam-gu Teheran-ro 1",
                        "si_nm": "Seoul", "sgg_nm": "Gangnam-gu"},
        })
    );
    assert_eq!(
        staged(&i).await,
        0,
        "the apply takes or drops every staged value"
    );
    assert_eq!(facts(&i, "F-2").await["nationality"], "KR");
    assert_eq!(facts(&i, "F-2").await["residence_status"], Value::Null);
    let ledgered = i
        .count(&format!(
            "SELECT count(*) FROM employee_corrections WHERE org_id = $1 AND import_run_id = '{run1}' \
             AND field IN ('nationality','residence_status','qualifications','address','personal_email','register_note')"
        ))
        .await;
    assert_eq!(ledgered, 7, "one ledger row per recorded fact");
    // A home address, a personal email and a note are staged apart: their text is nowhere
    // in the run's stored rows or its plan, in any spelling.
    for text in [
        "Teheran",
        "Van@Example",
        "Van@example",
        "Welding 2015",
        "Prefers nights",
    ] {
        let left = i
            .count(&format!(
                "SELECT (SELECT count(*) FROM data_import_rows WHERE org_id = $1 \
                   AND (raw_row::text LIKE '%{text}%' OR canonical_row::text LIKE '%{text}%')) \
                 + (SELECT count(*) FROM data_import_runs WHERE org_id = $1 \
                   AND dry_run_summary::text LIKE '%{text}%')"
            ))
            .await;
        assert_eq!(left, 0, "{text}");
    }

    // The same file again: the note the uploader reads on the record is equal, so nothing is
    // planned for it; the address and email they cannot read are kept, named, never compared.
    let addresses = address_rows(&i, "F-1").await;
    let (run_again, again) = run(&i, first).await;
    let row = serde_json::to_value(by_number(&again, "F-1")).unwrap();
    assert_eq!(row["outcome"], "unchanged", "{row}");
    assert_eq!(
        (&row["staged_facts"], &row["staged_kept"]),
        (&Value::Null, &json!(["address", "personal_email"]))
    );
    assert_eq!(kept(&again), ["F-1:address", "F-1:personal_email"]);
    assert_eq!(by_number(&again, "F-2").outcome, "unchanged");
    let before = facts(&i, "F-1").await;
    i.apply(run_again, &again.dry_run_digest).await.unwrap();
    assert_eq!(facts(&i, "F-1").await, before);
    assert_eq!(
        ledger_rows(&i, run_again).await,
        0,
        "nothing equal or kept is ledgered"
    );
    assert_eq!(staged(&i).await, 0);
    let changed: &[&str] = &[
        "F-1|Van Nguyen|2024-03-04|Vietnam|F-4|2019-03-02|2024-03-04|FISCAL_YEAR|ROTATION|Forklift operator|Welder|Prefers days|2023-12-31|Nguyen.Van@Example.com|Seoul Gangnam-gu Teheran-ro 1|Welding 2015-2018",
    ];
    let (run2, plan) = run(&i, changed).await;
    let row = serde_json::to_value(&plan.rows[0]).unwrap();
    assert_eq!(row["outcome"], "update", "{row}");
    // The changed note's current and new text come in the answer alone.
    assert_eq!(
        (&row["facts"], &row["staged_facts"], &row["staged_kept"]),
        (
            &json!([{"field": "residence_status", "from": "E-9", "to": "F-4"},
                    {"field": "register_note", "from": "Prefers nights", "to": "Prefers days"}]),
            &json!(["register_note"]),
            &json!(["address", "personal_email"])
        )
    );
    for text in ["Prefers nights", "Prefers days"] {
        let kept = i
            .count(&format!(
                "SELECT (SELECT count(*) FROM data_import_rows WHERE org_id = $1 \
                   AND (raw_row::text LIKE '%{text}%' OR canonical_row::text LIKE '%{text}%')) \
                 + (SELECT count(*) FROM data_import_runs WHERE org_id = $1 \
                   AND (dry_run_summary::text LIKE '%{text}%' OR mapping_profile::text LIKE '%{text}%'))"
            ))
            .await;
        assert_eq!(kept, 0, "{text} is stored");
    }
    i.apply(run2, &plan.dry_run_digest).await.unwrap();
    let now = facts(&i, "F-1").await;
    assert_eq!(
        (
            &now["residence_status"],
            &now["personal_email"],
            &now["register_note"]
        ),
        (
            &json!("F-4"),
            &json!("Van@example.com"),
            &json!("Prefers days")
        ),
        "a value the uploader cannot read is never overwritten"
    );
    // The screen judges what changed by the ledger, so the version is the time of the import's own rows.
    let untold = i
        .count(&format!(
            "SELECT count(*) FROM employees e JOIN employee_corrections c ON c.employee_id = e.id \
             WHERE e.org_id = $1 AND c.import_run_id = '{run2}' AND c.created_at <> e.updated_at"
        ))
        .await;
    assert_eq!(untold, 0);

    let preview =
        i.f.hr
            .preview_import_rollback(i.f.principal.clone(), run2)
            .await
            .unwrap();
    assert!(preview.blockers.is_empty(), "{:?}", preview.blockers);
    let shown = serde_json::to_string(&preview).unwrap();
    for text in ["Nguyen.Van", "Van@example", "Prefers"] {
        assert!(
            !shown.contains(text),
            "the rollback preview shows {text}: {shown}"
        );
    }
    let request = console_hr_adapter_postgres::import::rollback::RollbackRequest {
        preview_digest: preview.preview_digest.clone(),
        acknowledged: true,
        reason_code: Some("WRONG_FILE".into()),
        note: None,
        step_up: None,
    };
    let solo = console_hr_adapter_postgres::corrections::SecondPersonContext {
        other_eligible_holders: 0,
        sole_holder_refuse: false,
        routed: false,
    };
    i.f.hr
        .rollback_import(i.f.principal.clone(), run2, request, None, solo)
        .await
        .unwrap();
    assert_eq!(staged(&i).await, 0, "nothing staged outlives the rollback");
    assert_eq!(
        address_rows(&i, "F-1").await,
        addresses,
        "the kept address was never written"
    );
    let back = facts(&i, "F-1").await;
    assert_eq!(
        (
            &back["residence_status"],
            &back["personal_email"],
            &back["register_note"]
        ),
        (
            &json!("E-9"),
            &json!("Van@example.com"),
            &json!("Prefers nights")
        )
    );

    // The importer's own record: its facts are held, as a correction of one's own record is refused.
    sqlx::query(
        "UPDATE users SET employee_id = (SELECT id FROM employees WHERE org_id = $1 AND employee_number = 'F-1') \
         WHERE org_id = $1 AND id = $2",
    )
    .bind(i.org())
    .bind(i.f.principal.user_id.as_uuid())
    .execute(&i.owner)
    .await
    .unwrap();
    let own: &[&str] = &[
        "F-1|Van Nguyen|2024-03-04|Vietnam|E-9|2019-03-02|2025-01-01|FISCAL_YEAR|ROTATION|Forklift operator|Welder||2023-12-31|Own@Example.com||",
    ];
    let (run3, plan) = run(&i, own).await;
    let row = serde_json::to_value(&plan.rows[0]).unwrap();
    assert!(row["facts"].as_array().is_none_or(Vec::is_empty), "{row}");
    assert_eq!(
        row["facts_unread"],
        json!(["leave_base_date", "personal_email"]),
        "{row}"
    );
    i.apply(run3, &plan.dry_run_digest).await.unwrap();
    let own_after = facts(&i, "F-1").await;
    assert_eq!(
        (&own_after["leave_base_date"], &own_after["personal_email"]),
        (&json!("2024-03-04"), &json!("Van@example.com"))
    );
    assert_eq!(
        staged(&i).await,
        0,
        "a held value is dropped, never written"
    );
}
