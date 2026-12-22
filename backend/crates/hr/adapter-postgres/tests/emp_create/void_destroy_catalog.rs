// SPDX-License-Identifier: LicenseRef-Proprietary
//! The destroy's catalog guard: every table that names an employee (`employee_id`) and holds a
//! column classified `pd:personal` is either handled by `employee_void_destroy_pii` or exempt with
//! its reason. A new such table fails here until it is one or the other, and so does a stale entry.

use std::collections::BTreeSet;

use sqlx::PgPool;

/// Tables the destroy clears (wholly, by column, or through a trigger or queue it drives).
const HANDLED: &[(&str, &str)] = &[
    (
        "attendance_declared_overtime_approvals",
        "setup delete: reason text",
    ),
    ("attendance_entries", "setup delete: reason text"),
    (
        "attendance_overtime_approvals",
        "setup delete: decision reason",
    ),
    (
        "attendance_schedule_layers",
        "setup delete: cancel reason and evidence reference",
    ),
    ("change_set_lines", "setup delete: line comment"),
    ("employee_addresses", "rows deleted"),
    (
        "employee_bank_account_attestations",
        "old value and note cleared",
    ),
    (
        "employee_bank_account_history",
        "rows deleted by trigger with the personal data",
    ),
    (
        "employee_bank_accounts",
        "sealed account deleted by trigger with the personal data",
    ),
    ("employee_careers", "rows deleted"),
    (
        "employee_corrections",
        "old and new values cleared; setup delete: note",
    ),
    ("employee_emergency_contacts", "rows deleted"),
    (
        "employee_employment_profiles",
        "phone, pay and contract dates cleared",
    ),
    (
        "employee_exit_cases",
        "setup delete: notes, reasons and notice text",
    ),
    (
        "employee_group_transfers",
        "setup delete: consent and succession evidence references",
    ),
    (
        "employee_lifecycle_events",
        "setup delete: comment and cancel reason",
    ),
    ("employee_number_changes", "setup delete: note"),
    (
        "employee_person_bindings",
        "the person's revisions cleared unless another live record names them",
    ),
    (
        "employee_personal_facts",
        "names, nationality, e-mail and photo cleared",
    ),
    (
        "employee_photo_uploads",
        "every object queued in employee_photo_purges; the key names only ids",
    ),
    ("employee_register_facts", "sex, address and note cleared"),
    ("employee_residence_statuses", "rows deleted"),
    (
        "employee_rrn",
        "deleted by the employee_rrn_destroy_with_pii trigger",
    ),
    (
        "employee_rrn_history",
        "deleted by the employee_rrn_destroy_with_pii trigger",
    ),
    (
        "hr_certificates",
        "snapshot cleared; setup delete: purpose and void reason",
    ),
    ("import_run_row_snapshots", "before-image cleared"),
    ("org_unit_head_appointments", "setup delete: note"),
    ("payroll_run_exceptions", "setup delete: resolution reason"),
    ("roster_field_values", "rows deleted"),
    (
        "users",
        "an account on the person: name replaced, phone cleared",
    ),
];

/// Tables the destroy leaves, and why.
const EXEMPT: &[(&str, &str)] = &[
    (
        "account_link_requests",
        "ids and decision codes only; no note column exists",
    ),
    ("account_link_self_attestations", "ids only"),
    (
        "annual_leave_obligations",
        "dates and day counts of a kept leave record",
    ),
    (
        "attendance_close_snapshot_days",
        "minutes by category, dates and codes",
    ),
    ("attendance_crew_members", "ids and dates"),
    (
        "attendance_direct_import_events",
        "imported attendance source rows kept as evidence; their name cells are not cleared yet",
    ),
    ("attendance_exceptions", "codes, minutes and dates"),
    (
        "clock_recovery_requests",
        "employee and work date cleared by erase_clock_recovery_scope on destruction or tenant deletion, aggregate audit evidence retained",
    ),
    (
        "employee_bulk_job_items",
        "ids and the server's fixed outcome codes and messages of a bulk act",
    ),
    (
        "employee_contract_wages",
        "append-only wage terms; the source note is not cleared yet (its guard has no destroy exception)",
    ),
    (
        "employee_contracts",
        "contract terms: codes, dates and amounts",
    ),
    (
        "employee_exit_settlement_packages",
        "an exit settlement exists only for someone who worked and left, whom a void cannot name",
    ),
    (
        "employee_identity_resolutions",
        "ids of a merge, kept so the merged record resolves",
    ),
    ("employee_leave_balances", "amounts"),
    ("employee_pay_group_assignments", "ids and dates"),
    ("employment_assignments", "placements: ids and dates"),
    ("employment_backfill_findings", "codes, dates and ids"),
    (
        "employment_heads",
        "employment periods: ids, dates and codes",
    ),
    ("employment_source_bindings", "ids and digests"),
    ("import_run_effects", "ids and a digest"),
    ("insurance_filing_requests", "codes, dates and ids"),
    ("lifecycle_cases", "codes and the settings in force"),
    (
        "payroll_draft_lines",
        "payroll runs are refused in setup; after go-live the lines are payroll working records",
    ),
    (
        "payroll_retro_adjustments",
        "append-only adjustment evidence belongs to a payroll run, which cannot be created in setup",
    ),
    ("payroll_overtime_settlements", "amounts and dates"),
    (
        "payroll_wage_sources",
        "verified wage figures and their evidence reference",
    ),
    (
        "workplace_close_lines",
        "codes and ids; no note column exists",
    ),
];

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn every_personal_table_naming_an_employee_is_handled_by_the_destroy_or_exempt(pool: PgPool) {
    let catalog: BTreeSet<String> = sqlx::query_scalar(
        "SELECT DISTINCT c.relname::text FROM pg_class c \
           JOIN pg_namespace n ON n.oid = c.relnamespace AND n.nspname = 'public' \
           JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped \
          WHERE c.relkind IN ('r', 'p') AND col_description(c.oid, a.attnum) LIKE 'pd:personal%' \
            AND EXISTS (SELECT 1 FROM pg_attribute e WHERE e.attrelid = c.oid \
                          AND e.attname = 'employee_id' AND NOT e.attisdropped)",
    )
    .fetch_all(&pool)
    .await
    .unwrap()
    .into_iter()
    .collect();
    let listed: BTreeSet<String> = HANDLED
        .iter()
        .chain(EXEMPT)
        .map(|(table, why)| {
            assert!(!why.trim().is_empty(), "{table} needs its reason");
            (*table).to_owned()
        })
        .collect();
    assert_eq!(
        HANDLED.len() + EXEMPT.len(),
        listed.len(),
        "a table is listed twice"
    );
    let unlisted: Vec<_> = catalog.difference(&listed).collect();
    let stale: Vec<_> = listed.difference(&catalog).collect();
    assert!(
        unlisted.is_empty() && stale.is_empty(),
        "handle in employee_void_destroy_pii or exempt with a reason: {unlisted:?}; no longer in the catalog: {stale:?}"
    );
}
