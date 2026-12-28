// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{MyPayrollLine, PgPool, UserId, Uuid};

pub(super) fn assert_my_payroll_line_is_readiness_not_won(line: &MyPayrollLine) {
    let value = serde_json::to_value(line).unwrap();
    let object = value
        .as_object()
        .expect("MyPayrollLine serializes as a JSON object");
    let won_keys: Vec<&String> = object.keys().filter(|key| key.contains("won")).collect();
    assert!(
        won_keys.is_empty(),
        "MyPayrollLine is readiness, not won; unexpected keys {won_keys:?} in {value}"
    );
    for key in [
        "regular_hours",
        "overtime_hours",
        "night_hours",
        "holiday_hours",
        "gross_pay_source_present",
        "net_pay_source_present",
    ] {
        assert!(
            object.contains_key(key),
            "MyPayrollLine must keep hours / *_source_present ({key} missing) in {value}"
        );
    }
}

pub(super) async fn seed_org(owner_pool: &PgPool, org: Uuid, tag: &str) {
    sqlx::query(
        "INSERT INTO organizations (id, slug, name) VALUES ($1, $2, $3) ON CONFLICT (id) DO NOTHING",
    )
    .bind(org)
    .bind(format!(
        "org-{}",
        tag.chars()
            .map(|character| {
                if character.is_ascii_alphanumeric() {
                    character.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect::<String>()
    ))
    .bind(format!("Org {tag}"))
    .execute(owner_pool)
    .await
    .unwrap();
}

/// Issues the payslip of one person's line, as the run's payslip step stores it.
pub(super) async fn issue_slip(owner_pool: &PgPool, employee: Uuid, recipient: UserId) {
    // rls-arming: ok fixture stores what issuing a payslip leaves behind.
    let issued = sqlx::query(
        "WITH line AS (SELECT org_id, run_id, id, employee_id FROM payroll_draft_lines WHERE employee_id = $1), \
              doc AS (INSERT INTO inbox_docs (org_id, recipient_user_id, kind, title) \
                SELECT org_id, $2, 'payslip', 'Synthetic payslip' FROM line RETURNING id) \
         INSERT INTO payroll_payslip_deliveries (org_id, run_id, line_id, employee_id, inbox_doc_id) \
         SELECT line.org_id, line.run_id, line.id, line.employee_id, doc.id FROM line, doc",
    )
    .bind(employee)
    .bind(recipient.as_uuid())
    .execute(owner_pool)
    .await
    .unwrap();
    assert_eq!(issued.rows_affected(), 1);
}
