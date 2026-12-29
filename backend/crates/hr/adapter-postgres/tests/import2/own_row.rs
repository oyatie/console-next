// SPDX-License-Identifier: LicenseRef-Proprietary
//! Nobody changes their own record through a file: the line of the person who uploaded it and
//! the line of the person who applies it are left to somebody else, every difference named, and
//! all other lines are written. An operations account that is the only holder writes its own
//! line, flagged for review, as it does on the record.

use console_hr_adapter_postgres::import::types::EmployeeImportDryRunSummary;
use console_hr_domain::import::detect::WorkbookMappingRequest;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::harness::synthetic_identity::synthetic_rrn;
use crate::harness::{Importer, decisions, importer, table};

const HEADER: [&str; 7] = [
    "employee_number",
    "name",
    "position",
    "employment_type",
    "nationality",
    "personal_email",
    "rrn",
];

/// Somebody on file with a number and a position, nothing else recorded.
pub(crate) async fn on_file(i: &Importer, number: &str, name: &str) -> Uuid {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (org_id, company, name, employee_number, position, source_filename, \
           source_sheet, source_row, source_key, hire_date) \
         VALUES ($1, 'Co', $2, $3, 'Assistant', 'console', 'console', 1, $4, '2025-01-02') RETURNING id",
    )
    .bind(i.org())
    .bind(name)
    .bind(number)
    .bind(Uuid::new_v4().to_string())
    .fetch_one(&i.owner)
    .await
    .unwrap();
    sqlx::query("SELECT console_bind_employee_person($1, $2, $3)")
        .bind(i.org())
        .bind(id)
        .bind(i.f.principal.user_id.as_uuid())
        .execute(&i.owner)
        .await
        .unwrap();
    id
}

pub(crate) async fn link(i: &Importer, employee: Uuid) {
    sqlx::query("UPDATE users SET employee_id = $3 WHERE org_id = $1 AND id = $2")
        .bind(i.org())
        .bind(i.f.principal.user_id.as_uuid())
        .bind(employee)
        .execute(&i.owner)
        .await
        .unwrap();
}

/// Uploads and plans one line per `(number, name)`, each asking for every kind of change.
pub(crate) async fn plan(
    i: &Importer,
    people: &[(&str, &str)],
) -> (Uuid, EmployeeImportDryRunSummary) {
    let lines: Vec<Vec<String>> = (people.iter())
        .map(|&(number, name)| {
            [
                number,
                name,
                "Manager",
                "REGULAR",
                "Vietnam",
                "a@example.com",
            ]
            .map(str::to_owned)
            .into_iter()
            .chain([synthetic_rrn(name)])
            .collect()
        })
        .collect();
    let cells: Vec<Vec<&str>> = (lines.iter())
        .map(|line| line.iter().map(String::as_str).collect())
        .collect();
    let rows: Vec<&[&str]> = std::iter::once(&HEADER[..])
        .chain(cells.iter().map(Vec::as_slice))
        .collect();
    let run = i
        .preview(
            "titles.xlsx",
            &[table("Titles", 0, &rows)],
            &WorkbookMappingRequest::default(),
        )
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, decisions()).await;
    assert_eq!(plan.review.blocking, 0, "{:?}", plan.review.items);
    (run, plan)
}

/// What the record of `employee` holds of the fields the files here change.
pub(crate) async fn record(i: &Importer, employee: Uuid) -> Value {
    sqlx::query_scalar(
        "SELECT jsonb_build_object('position', e.position, 'birth_date', e.birth_date, \
           'employment_type', p.employment_type, 'nationality', f.nationality, 'email', f.personal_email, \
           'rrn', EXISTS (SELECT 1 FROM employee_rrn r WHERE r.org_id = e.org_id AND r.employee_id = e.id), \
           'corrections', (SELECT count(*) FROM employee_corrections c \
                           WHERE c.org_id = e.org_id AND c.employee_id = e.id)) \
         FROM employees e \
         LEFT JOIN employee_employment_profiles p ON p.org_id = e.org_id AND p.employee_id = e.id \
         LEFT JOIN employee_personal_facts f ON f.org_id = e.org_id AND f.employee_id = e.id \
         WHERE e.org_id = $1 AND e.id = $2",
    )
    .bind(i.org())
    .bind(employee)
    .fetch_one(&i.owner)
    .await
    .unwrap()
}

/// A colleague's new position is no part of the import: their line names it for the dated order.
pub(crate) fn position_to_order(plan: &EmployeeImportDryRunSummary, employee: Uuid) {
    let row = (plan.rows.iter()).find(|row| row.employee_id == Some(employee));
    assert_eq!(
        serde_json::to_value(&row.unwrap().deferred).unwrap(),
        json!([{"field": "position", "from": "Assistant", "to": "Manager", "route": "lifecycle_transfer"}])
    );
}

/// The `(outcome, fields left to somebody else)` of the line of `employee`.
pub(crate) fn line(
    plan: &EmployeeImportDryRunSummary,
    employee: Uuid,
) -> (&'static str, Vec<String>) {
    let row = (plan.rows.iter())
        .find(|row| row.employee_id == Some(employee))
        .unwrap();
    let shown = serde_json::to_value(row).unwrap();
    let held = (shown["deferred"].as_array().into_iter().flatten())
        .filter(|d| d["route"] == "own_record" || d["route"] == "makers_record")
        .map(|d| d["field"].as_str().unwrap().to_owned())
        .collect();
    (row.outcome, held)
}

pub(crate) const HELD: [&str; 6] = [
    "position",
    "birth_date",
    "employment_type",
    "nationality",
    "personal_email",
    "rrn",
];

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_line_of_whoever_uploads_is_left_to_somebody_else(pool: PgPool) {
    let i = importer(pool).await;
    let own = on_file(&i, "O-1", "Own Clerk").await;
    let other = on_file(&i, "O-2", "Other Person").await;
    i.operating().await;
    link(&i, own).await;
    let before = record(&i, own).await;

    let (run, plan) = plan(&i, &[("O-1", "Own Clerk"), ("O-2", "Other Person")]).await;
    assert_eq!(
        line(&plan, own),
        ("unchanged", HELD.map(str::to_owned).to_vec())
    );
    assert_eq!(line(&plan, other), ("update", Vec::new()));
    position_to_order(&plan, other);
    let shown = serde_json::to_value(&plan.rows[0].deferred[0]).unwrap();
    assert_eq!(
        shown,
        json!({"field": "position", "from": "Assistant", "to": "Manager", "route": "own_record"})
    );

    let report = i.apply(run, &plan.dry_run_digest).await.unwrap();
    assert_eq!((report.inserted, report.updated), (0, 1));
    assert_eq!(
        record(&i, own).await,
        before,
        "nothing of the own line is written"
    );
    let written = record(&i, other).await;
    assert_eq!(
        (
            &written["position"],
            &written["employment_type"],
            &written["nationality"],
            &written["rrn"]
        ),
        (
            &json!("Assistant"),
            &json!("REGULAR"),
            &json!("VN"),
            &json!(true)
        )
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_line_of_whoever_applies_is_checked_when_they_apply(pool: PgPool) {
    let mut i = importer(pool).await;
    let uploader = on_file(&i, "O-1", "Own Clerk").await;
    let applier = on_file(&i, "O-2", "Second Clerk").await;
    let other = on_file(&i, "O-3", "Other Person").await;
    i.operating().await;
    link(&i, uploader).await;
    let people = [
        ("O-1", "Own Clerk"),
        ("O-2", "Second Clerk"),
        ("O-3", "Other Person"),
    ];
    let (run, seen) = plan(&i, &people).await;
    assert_eq!(line(&seen, applier).0, "update");

    i.f.principal.user_id = console_platform_test_support::seed_active_user(
        &i.owner,
        i.org(),
        "SUPER_ADMIN",
        "Second clerk",
    )
    .await;
    link(&i, applier).await;
    let before = (record(&i, uploader).await, record(&i, applier).await);
    let refused = i.apply(run, &seen.dry_run_digest).await.unwrap_err();
    assert_eq!(refused.code, "rows_changed_since_preview");
    let named = refused.refusals.unwrap();
    assert_eq!(named.as_array().unwrap().len(), 1, "{named}");
    assert_eq!(
        (&named[0]["row"], &named[0]["outcome_now"]),
        (&json!(3), &json!("unchanged"))
    );
    assert_eq!(
        record(&i, other).await["position"],
        "Assistant",
        "nothing was written"
    );

    let again = i.dry_run(run, decisions()).await;
    for own in [uploader, applier] {
        assert_eq!(
            line(&again, own),
            ("unchanged", HELD.map(str::to_owned).to_vec())
        );
    }
    let report = i.apply(run, &again.dry_run_digest).await.unwrap();
    assert_eq!(report.updated, 1);
    assert_eq!(
        (record(&i, uploader).await, record(&i, applier).await),
        before
    );
    position_to_order(&again, other);
    let written = record(&i, other).await;
    assert_eq!(
        (&written["position"], &written["nationality"]),
        (&json!("Assistant"), &json!("VN"))
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_sole_administrator_sets_up_with_themselves_on_the_list(pool: PgPool) {
    let mut i = importer(pool).await;
    sqlx::query("UPDATE users SET is_tenant_ops = true WHERE org_id = $1 AND id = $2")
        .bind(i.org())
        .bind(i.f.principal.user_id.as_uuid())
        .execute(&i.owner)
        .await
        .unwrap();
    i.f.principal = i.f.principal.clone().with_tenant_ops(true);
    let flagged = "SELECT count(*) FROM audit_events WHERE org_id = $1 \
                   AND action = 'authz.own_record.break_glass' AND (after_snap->>'review_required')::BOOLEAN";

    // The first list brings them in like everybody else: a new person is no change of a record.
    let (run, first) = plan(&i, &[("O-1", "Sole Admin"), ("O-2", "Other Person")]).await;
    assert_eq!(first.insert_candidates, 2);
    i.apply(run, &first.dry_run_digest).await.unwrap();
    assert_eq!(i.count(flagged).await, 0);

    // The corrected list, once they are linked to their record: nobody else could write it.
    let own = i.person("Sole Admin").await.0;
    link(&i, own).await;
    sqlx::query("UPDATE employees SET position = 'Assistant' WHERE org_id = $1")
        .bind(i.org())
        .execute(&i.owner)
        .await
        .unwrap();
    let (run, second) = plan(&i, &[("O-1", "Sole Admin"), ("O-2", "Other Person")]).await;
    assert_eq!(line(&second, own), ("update", Vec::new()));
    i.apply(run, &second.dry_run_digest).await.unwrap();
    assert_eq!(record(&i, own).await["position"], "Manager");
    assert_eq!(
        i.count(flagged).await,
        1,
        "their own line is flagged for review, once"
    );
}
