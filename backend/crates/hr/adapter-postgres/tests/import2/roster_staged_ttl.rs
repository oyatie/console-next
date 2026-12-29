// SPDX-License-Identifier: LicenseRef-Proprietary
//! A run never applied keeps its staged home address, personal email and note only until
//! the staged-identity TTL; a person on file takes an address or email only while the
//! record has none.

use sqlx::PgPool;

use crate::harness::{Importer, importer};
use crate::roster_sheet::{run, staged};
use serde_json::{Value, json};

/// A run never applied keeps its staged values only until the staged-identity TTL: the
/// next preview of the tenant drops what is older.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_abandoned_run_keeps_its_staged_facts_only_until_the_ttl(pool: PgPool) {
    let i = importer(pool).await;
    let rows: &[&str] = &["T-1|Tess Park|2024-03-04|||||||||Old note||tess@example.com||"];
    let (abandoned, _) = run(&i, rows).await;
    assert_eq!(staged(&i).await, 2);
    sqlx::query("UPDATE data_import_row_facts SET created_at = now() - interval '400 days' WHERE run_id = $1")
        .bind(abandoned)
        .execute(&i.owner)
        .await
        .unwrap();
    let (_, _) = run(&i, rows).await;
    assert_eq!(
        i.count(&format!("SELECT count(*) FROM data_import_row_facts WHERE org_id = $1 AND run_id = '{abandoned}'"))
            .await,
        0
    );
    assert_eq!(staged(&i).await, 2, "the fresh run's own values stay");
}

/// The schedule loop's pass drops an abandoned run's staged values at the TTL though the tenant
/// never previews again, and leaves a fresh run's.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_schedule_pass_drops_an_abandoned_runs_staged_facts_at_the_ttl(pool: PgPool) {
    let i = importer(pool).await;
    let rows: &[&str] = &["T-1|Tess Park|2024-03-04|||||||||Old note||tess@example.com||"];
    let (abandoned, _) = run(&i, rows).await;
    let (_, _) = run(&i, rows).await;
    assert_eq!(staged(&i).await, 4);
    sqlx::query("UPDATE data_import_row_facts SET created_at = now() - interval '400 days' WHERE run_id = $1")
        .bind(abandoned)
        .execute(&i.owner)
        .await
        .unwrap();
    i.f.hr.purge_expired_import_stages().await.unwrap();
    assert_eq!(
        i.count(&format!("SELECT count(*) FROM data_import_row_facts WHERE org_id = $1 AND run_id = '{abandoned}'"))
            .await,
        0
    );
    assert_eq!(staged(&i).await, 2, "the fresh run's own values stay");
}

/// A person on file takes a home address and email the uploader cannot read only while the
/// record has none; one that differs from it is a change left out, named and never written.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_on_file_takes_an_address_and_email_only_while_the_record_has_none(pool: PgPool) {
    let i = importer(pool).await;
    let (first, plan) = run(&i, &["T-1|Tess Park|2024-03-04|||||||||||||"]).await;
    i.apply(first, &plan.dry_run_digest).await.unwrap();

    let (fill, plan) = run(
        &i,
        &["T-1|Tess Park|2024-03-04|||||||||||tess@example.com|Seoul Gangnam-gu Teheran-ro 1|"],
    )
    .await;
    let row = serde_json::to_value(&plan.rows[0]).unwrap();
    assert_eq!(
        (&row["outcome"], &row["staged_facts"]),
        (&json!("update"), &json!(["address", "personal_email"])),
        "{row}"
    );
    assert!(kept(&plan).is_empty());
    i.apply(fill, &plan.dry_run_digest).await.unwrap();
    assert_eq!(ledger_rows(&i, fill).await, 2);

    let (again, plan) = run(
        &i,
        &["T-1|Tess Park|2024-03-04|||||||||||other@example.com|Busan Haeundae-gu Haeundae-ro 1|"],
    )
    .await;
    let row = serde_json::to_value(&plan.rows[0]).unwrap();
    assert_eq!(
        (&row["outcome"], &row["staged_facts"]),
        (&json!("unchanged"), &Value::Null),
        "{row}"
    );
    assert_eq!(kept(&plan), ["T-1:address", "T-1:personal_email"]);
    i.apply(again, &plan.dry_run_digest).await.unwrap();
    assert_eq!(ledger_rows(&i, again).await, 0);
    assert_eq!(staged(&i).await, 0, "a kept value is dropped at the apply");
    let email: Option<String> = sqlx::query_scalar(
        "SELECT f.personal_email FROM employee_personal_facts f JOIN employees e ON e.org_id = f.org_id \
           AND e.id = f.employee_id WHERE f.org_id = $1 AND e.employee_number = 'T-1'",
    )
    .bind(i.org())
    .fetch_one(&i.owner)
    .await
    .unwrap();
    assert_eq!(email.as_deref(), Some("tess@example.com"));

    // The kept re-run changed nothing, so the earlier run still rolls back, and its
    // address and email go back to empty.
    let preview =
        i.f.hr
            .preview_import_rollback(i.f.principal.clone(), fill)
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
        .rollback_import(i.f.principal.clone(), fill, request, None, solo)
        .await
        .unwrap();
    let cleared: (Option<String>, Option<uuid::Uuid>) = sqlx::query_as(
        "SELECT f.personal_email, r.address_id FROM employees e \
         LEFT JOIN employee_personal_facts f ON f.org_id = e.org_id AND f.employee_id = e.id \
         LEFT JOIN employee_register_facts r ON r.org_id = e.org_id AND r.employee_id = e.id \
         WHERE e.org_id = $1 AND e.employee_number = 'T-1'",
    )
    .bind(i.org())
    .fetch_one(&i.owner)
    .await
    .unwrap();
    assert_eq!(cleared, (None, None));
    assert_eq!(staged(&i).await, 0);
}

/// A person's address rows, history included.
pub(crate) async fn address_rows(i: &Importer, number: &str) -> i64 {
    i.count(&format!(
        "SELECT count(*) FROM employee_addresses a JOIN employees e ON e.org_id = a.org_id \
           AND e.id = a.employee_id WHERE a.org_id = $1 AND e.employee_number = '{number}'"
    ))
    .await
}

pub(crate) async fn ledger_rows(i: &Importer, run: uuid::Uuid) -> i64 {
    i.count(&format!(
        "SELECT count(*) FROM employee_corrections WHERE org_id = $1 AND import_run_id = '{run}'"
    ))
    .await
}

/// A staged fact that differs from the record, as the row leaves it to a correction: by its field alone.
pub(crate) fn left_out(field: &str) -> Value {
    json!([{"field": field, "from": null, "to": null, "route": "correction"}])
}

/// The changes left out that the review names, as `number:field`.
pub(crate) fn kept(
    plan: &console_hr_adapter_postgres::import::types::EmployeeImportDryRunSummary,
) -> Vec<String> {
    (plan.review.items.iter())
        .filter(|item| item.reason == "deferred_change")
        .map(|item| {
            assert!(!item.blocking && item.value.is_none(), "{item:?}");
            let row = plan.rows.iter().find(|r| Some(r.row) == item.row).unwrap();
            format!(
                "{}:{}",
                row.employee_number.as_deref().unwrap_or_default(),
                item.field.unwrap_or_default()
            )
        })
        .collect()
}
