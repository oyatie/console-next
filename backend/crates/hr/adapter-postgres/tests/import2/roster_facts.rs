// SPDX-License-Identifier: LicenseRef-Proprietary
//! Every roster column a client sends has a home: nationality, residence status, first
//! hire date, annual-leave base date and settlement basis, work arrangement, numbered
//! qualification columns, the note and the severance interim-settlement date land on the
//! person with a ledger row each; a cell the record contradicts is held, never refusing
//! the row; a re-import changes what differs and its rollback puts it back.

use console_hr_domain::import::detect::WorkbookMappingRequest;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::harness::{Importer, decisions, importer, table};

/// Each column under its field's own key (the Korean labels are proved by the domain's
/// label test); the qualifications run over two numbered columns.
const HEADER: [&str; 16] = [
    "employee_number",
    "name",
    "hire_date",
    "nationality",
    "residence_status",
    "first_hire_date",
    "leave_base_date",
    "leave_settlement_basis",
    "work_arrangement",
    "qualifications1",
    "qualifications2",
    "register_note",
    "severance_interim_date",
    "personal_email",
    "address",
    "register_note2",
];

async fn facts(i: &Importer, number: &str) -> Value {
    sqlx::query_scalar(
        "SELECT jsonb_build_object('nationality', f.nationality, 'residence_status', f.residence_status, \
         'first_hire_date', f.first_hire_date, 'leave_base_date', f.leave_base_date, \
         'leave_settlement_basis', f.leave_settlement_basis, 'work_arrangement', f.work_arrangement, \
         'qualifications', f.qualifications, 'severance_interim_date', f.severance_interim_date, \
         'register_note', r.register_note, 'personal_email', f.personal_email, \
         'address', (SELECT jsonb_strip_nulls(to_jsonb(a) - '{org_id,id,employee_id,created_by,created_at}'::text[]) \
                     FROM employee_addresses a WHERE a.org_id = r.org_id AND a.id = r.address_id)) \
         FROM employees e LEFT JOIN employee_personal_facts f ON f.org_id = e.org_id AND f.employee_id = e.id \
         LEFT JOIN employee_register_facts r ON r.org_id = e.org_id AND r.employee_id = e.id \
         WHERE e.org_id = $1 AND e.employee_number = $2",
    )
    .bind(i.org())
    .bind(number)
    .fetch_one(&i.owner)
    .await
    .unwrap()
}

async fn run(
    i: &Importer,
    rows: &[&[&str]],
) -> (
    uuid::Uuid,
    console_hr_adapter_postgres::import::types::EmployeeImportDryRunSummary,
) {
    let run = i
        .preview(
            "roster.xlsx",
            &[table("Roster", 0, rows)],
            &WorkbookMappingRequest::default(),
        )
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, decisions()).await;
    assert_eq!(plan.review.blocking, 0, "{:?}", plan.review.items);
    (run, plan)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn roster_facts_land_on_the_person_and_a_rollback_puts_them_back(pool: PgPool) {
    let i = importer(pool).await;
    let first: &[&[&str]] = &[
        &HEADER,
        &[
            "F-1",
            "Van Nguyen",
            "2024-03-04",
            "Vietnam",
            "E-9",
            "2019-03-02",
            "2024-03-04",
            "FISCAL_YEAR",
            "ROTATION",
            "Forklift operator",
            "Welder",
            "Prefers nights",
            "2023-12-31",
            "Van@Example.com",
            "Seoul Gangnam-gu Teheran-ro 1",
            "Welding 2015-2018",
        ],
        &[
            "F-2",
            "Summer Kim",
            "2024-03-04",
            "South Korea",
            "E-9",
            "2030-01-01",
            "",
            "",
            "Five days",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
        ],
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
    assert_eq!(foreign["facts"].as_array().unwrap().len(), 8, "{foreign}");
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
            "severance_interim_date": "2023-12-31", "register_note": null,
            "personal_email": null, "address": null,
        })
    );
    assert_eq!(facts(&i, "F-2").await["nationality"], "KR");
    assert_eq!(facts(&i, "F-2").await["residence_status"], Value::Null);
    let ledgered = i
        .count(&format!(
            "SELECT count(*) FROM employee_corrections WHERE org_id = $1 AND import_run_id = '{run1}' \
             AND field IN ('nationality','residence_status','qualifications')"
        ))
        .await;
    assert_eq!(ledgered, 4, "one ledger row per recorded fact");
    // A home address, a personal email and a note have no import field: their text is
    // nowhere in the run's staging or its plan.
    for text in ["Teheran", "Van@Example", "Welding 2015", "Prefers nights"] {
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

    // The same file again changes nothing; a new residence status is one update.
    let (_, again) = run(&i, first).await;
    assert!(
        again.rows.iter().all(|r| r.outcome == "unchanged"),
        "{:?}",
        again.rows
    );
    let changed: &[&[&str]] = &[
        &HEADER,
        &[
            "F-1",
            "Van Nguyen",
            "2024-03-04",
            "Vietnam",
            "F-4",
            "2019-03-02",
            "2024-03-04",
            "FISCAL_YEAR",
            "ROTATION",
            "Forklift operator",
            "Welder",
            "Prefers nights",
            "2023-12-31",
            "Van@Example.com",
            "Seoul Gangnam-gu Teheran-ro 1",
            "Welding 2015-2018",
        ],
    ];
    let (run2, plan) = run(&i, changed).await;
    let row = serde_json::to_value(&plan.rows[0]).unwrap();
    assert_eq!(row["outcome"], "update", "{row}");
    assert_eq!(
        row["facts"],
        json!([{"field": "residence_status", "from": "E-9", "to": "F-4"}])
    );
    i.apply(run2, &plan.dry_run_digest).await.unwrap();
    assert_eq!(facts(&i, "F-1").await["residence_status"], "F-4");

    let preview =
        i.f.hr
            .preview_import_rollback(i.f.principal.clone(), run2)
            .await
            .unwrap();
    assert!(preview.blockers.is_empty(), "{:?}", preview.blockers);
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
    assert_eq!(facts(&i, "F-1").await["residence_status"], "E-9");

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
    let own: &[&[&str]] = &[
        &HEADER,
        &[
            "F-1",
            "Van Nguyen",
            "2024-03-04",
            "Vietnam",
            "E-9",
            "2019-03-02",
            "2025-01-01",
            "FISCAL_YEAR",
            "ROTATION",
            "Forklift operator",
            "Welder",
            "",
            "2023-12-31",
            "",
            "",
            "",
        ],
    ];
    let (run3, plan) = run(&i, own).await;
    let row = serde_json::to_value(&plan.rows[0]).unwrap();
    assert!(row["facts"].as_array().is_none_or(Vec::is_empty), "{row}");
    assert_eq!(row["facts_unread"], json!(["leave_base_date"]), "{row}");
    i.apply(run3, &plan.dry_run_digest).await.unwrap();
    assert_eq!(facts(&i, "F-1").await["leave_base_date"], "2024-03-04");
}
