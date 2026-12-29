// SPDX-License-Identifier: LicenseRef-Proprietary
//! A roster's emergency contact: staged apart from the stored row, written only for a person
//! with no contact as one the employee has not confirmed (source IMPORT), kept for a person
//! with one, confirmed by the employee's own save, and voided by the run's rollback.

use console_hr_adapter_postgres::me_profile::UpdateMeProfileRequest;
use console_hr_domain::personal::EmergencyContactInput;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use console_hr_adapter_postgres::import::types::EmployeeImportDryRunSummary;
use console_hr_domain::import::detect::WorkbookMappingRequest;

use crate::harness::{Importer, decisions, importer, table};
use crate::own_row_makers::sign_in;
use crate::roster_sheet::staged;
use crate::roster_staged_ttl::{kept, ledger_rows, left_out};

/// One contact row as stored: name, relation, phone, notified, basis, source, confirmed.
type Stored = (
    String,
    String,
    String,
    bool,
    Option<String>,
    Option<String>,
    bool,
);

async fn live(i: &Importer, number: &str) -> Vec<Stored> {
    sqlx::query_as(
        "SELECT c.name, c.relation, c.phone_e164, c.contact_notified, c.basis, c.source, \
                c.confirmed_at IS NOT NULL FROM employee_emergency_contacts c \
         JOIN employees e ON e.org_id = c.org_id AND e.id = c.employee_id \
         WHERE c.org_id = $1 AND e.employee_number = $2 AND c.voided_at IS NULL ORDER BY c.seq",
    )
    .bind(i.org())
    .bind(number)
    .fetch_all(&i.owner)
    .await
    .unwrap()
}

/// Previews and plans one person with an emergency contact cell.
async fn run(
    i: &Importer,
    (number, name, contact): (&str, &str, &str),
) -> (Uuid, EmployeeImportDryRunSummary) {
    let rows: &[&[&str]] = &[
        &["employee_number", "name", "hire_date", "emergency_contacts"],
        &[number, name, "2024-03-04", contact],
    ];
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

async fn roll_back(
    i: &Importer,
    run: Uuid,
) -> console_hr_adapter_postgres::import::rollback::RollbackPreview {
    let preview =
        i.f.hr
            .preview_import_rollback(i.f.principal.clone(), run)
            .await
            .unwrap();
    if preview.blockers.is_empty() {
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
            .rollback_import(i.f.principal.clone(), run, request, None, solo)
            .await
            .unwrap();
    }
    preview
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_imported_contact_fills_an_empty_record_is_kept_after_and_rolls_back(pool: PgPool) {
    let i = importer(pool).await;
    let (first, plan) = run(&i, ("EC-1", "Avery Stone", "Hana Lee/SPOUSE/010-1234-5678")).await;
    let row = serde_json::to_value(&plan.rows[0]).unwrap();
    assert_eq!(row["staged_facts"], json!(["emergency_contacts"]), "{row}");
    for text in ["Hana Lee", "1234-5678"] {
        let stored = i
            .count(&format!(
                "SELECT (SELECT count(*) FROM data_import_rows WHERE org_id = $1 \
                   AND (raw_row::text LIKE '%{text}%' OR canonical_row::text LIKE '%{text}%')) \
                 + (SELECT count(*) FROM data_import_runs WHERE org_id = $1 \
                   AND (dry_run_summary::text LIKE '%{text}%' OR mapping_profile::text LIKE '%{text}%'))"
            ))
            .await;
        assert_eq!(stored, 0, "{text}");
    }
    i.apply(first, &plan.dry_run_digest).await.unwrap();
    let imported: Stored = (
        "Hana Lee".into(),
        "SPOUSE".into(),
        "+821012345678".into(),
        false,
        None,
        Some("IMPORT".into()),
        false,
    );
    assert_eq!(live(&i, "EC-1").await, std::slice::from_ref(&imported));
    assert_eq!(staged(&i).await, 0);

    // The same contact again says nothing new; another one is a change left out.
    let (same, plan) = run(&i, ("EC-1", "Avery Stone", "Hana Lee/010-1234-5678")).await;
    let row = serde_json::to_value(&plan.rows[0]).unwrap();
    assert_eq!(
        (&row["outcome"], &row["deferred"]),
        (&json!("unchanged"), &serde_json::Value::Null),
        "{row}"
    );
    assert!(kept(&plan).is_empty());
    i.apply(same, &plan.dry_run_digest).await.unwrap();
    let (later, plan) = run(&i, ("EC-1", "Avery Stone", "Jin Park/PARENT/010-9999-0000")).await;
    let row = serde_json::to_value(&plan.rows[0]).unwrap();
    assert_eq!(
        (&row["outcome"], &row["deferred"]),
        (&json!("unchanged"), &left_out("emergency_contacts")),
        "{row}"
    );
    assert_eq!(kept(&plan), ["EC-1:emergency_contacts"]);
    i.apply(later, &plan.dry_run_digest).await.unwrap();
    assert_eq!(ledger_rows(&i, later).await, 0);
    assert_eq!(live(&i, "EC-1").await, [imported]);

    // The first run's rollback voids the contact it wrote.
    let preview = roll_back(&i, first).await;
    assert!(preview.blockers.is_empty(), "{:?}", preview.blockers);
    assert!(
        !serde_json::to_string(&preview)
            .unwrap()
            .contains("Hana Lee"),
        "the rollback preview shows the contact"
    );
    assert!(live(&i, "EC-1").await.is_empty());
    assert_eq!(staged(&i).await, 0);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_employees_save_confirms_an_imported_contact_and_holds_the_rollback(pool: PgPool) {
    let mut i = importer(pool).await;
    let (first, plan) = run(&i, ("EC-2", "Blake Moon", "Hana Lee/SPOUSE/010-1234-5678")).await;
    i.apply(first, &plan.dry_run_digest).await.unwrap();
    let (id, _, _) = i.person("Blake Moon").await;
    sqlx::query("UPDATE users SET employee_id = $1 WHERE id = $2")
        .bind(id)
        .bind(*i.f.principal.user_id.as_uuid())
        .execute(&i.owner)
        .await
        .unwrap();
    let pending = |profile: &console_hr_adapter_postgres::me_profile::MeProfileResponse| {
        profile
            .emergency_contacts
            .iter()
            .map(|c| c.pending)
            .collect::<Vec<_>>()
    };
    let profile = i.f.hr.get_me_profile(i.f.principal.clone()).await.unwrap();
    assert_eq!(pending(&profile), [true]);

    // The employee's one save, the contact told, confirms it.
    let confirm: EmergencyContactInput = serde_json::from_value(json!({
        "name": "Hana Lee", "relation": "SPOUSE", "phone": "010-1234-5678", "contact_notified": true
    }))
    .unwrap();
    i.f.hr
        .update_me_profile(
            i.f.principal.clone(),
            UpdateMeProfileRequest {
                bank_account: None,
                phone: None,
                emergency_contacts: Some(vec![confirm]),
            },
            None,
        )
        .await
        .unwrap();
    let profile = i.f.hr.get_me_profile(i.f.principal.clone()).await.unwrap();
    assert_eq!(pending(&profile), [false]);
    let confirmed = live(&i, "EC-2").await;
    assert_eq!(confirmed.len(), 1);
    let (_, _, _, notified, basis, source, confirmed_at) = &confirmed[0];
    assert_eq!(
        (notified, basis.is_some(), source.as_deref(), confirmed_at),
        (&true, true, Some("EMPLOYEE"), &true)
    );

    // After go-live the employee's confirmation holds the run's rollback.
    i.operating().await;
    sign_in(&mut i, "Undoing Clerk").await;
    let preview = roll_back(&i, first).await;
    assert!(
        preview.blockers.iter().any(|b| b.employee_id == id),
        "{:?}",
        preview.blockers
    );
    assert_eq!(live(&i, "EC-2").await, confirmed);
}
