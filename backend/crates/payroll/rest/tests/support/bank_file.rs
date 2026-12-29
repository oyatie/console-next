// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, dead_code)]
//! The bank transfer export's address, a calculated net for the run's only line, the file as
//! served and the audit record of the last export.

use http::StatusCode;
use tower::ServiceExt as _;

use crate::harness::Harness;

pub fn bank(run: uuid::Uuid) -> String {
    format!("/api/v1/payroll/runs/{run}/bank-transfer-export?export_purpose=payout")
}

/// Gives the run's only line a calculated net.
// rls-arming: ok owner seeds the calculation before requests use console_rt.
pub async fn calculate(h: &Harness, run: uuid::Uuid, net: i64) {
    sqlx::query(
        "INSERT INTO payroll_line_calculations (org_id, run_id, line_id, version, gross_won, \
         deductions, total_deductions_won, net_won, tax_table_version) \
         SELECT org_id, run_id, id, 1, $2 + 300000, '[]', 300000, $2, 'NTS-2026' \
           FROM payroll_draft_lines WHERE run_id = $1",
    )
    .bind(run)
    .bind(net)
    .execute(&h.pool)
    .await
    .unwrap();
}

/// The run asked about days of its only person that no run listed and about hours nobody had
/// approved, and no longer does.
// rls-arming: ok owner seeds the emptied questions before requests use console_rt.
pub async fn question_emptied(h: &Harness, run: uuid::Uuid) {
    sqlx::query(
        "INSERT INTO payroll_run_exceptions (org_id, run_id, employee_id, employee_display_name, kind, \
         severity, summary_ko, detail) \
         SELECT org_id, run_id, employee_id, employee_display_name, q.kind, 'warn', 'emptied', q.detail \
           FROM payroll_draft_lines, (VALUES ('PRORATION', '{\"unlisted_days\": []}'::jsonb), \
             ('OVERTIME_ALLOWANCE', '{\"overtime_open_minutes\": null}')) q (kind, detail) WHERE run_id = $1",
    )
    .bind(run)
    .execute(&h.pool)
    .await
    .unwrap();
}

/// The file as served: status, the file name it is saved under, and its bytes.
pub async fn download(app: &axum::Router, token: &str, uri: &str) -> (StatusCode, String, Vec<u8>) {
    let request = http::Request::builder()
        .uri(uri)
        .header(http::header::AUTHORIZATION, format!("Bearer {token}"))
        .body(axum::body::Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let name = response
        .headers()
        .get(http::header::CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let bytes = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    (status, name, bytes.to_vec())
}

/// The audit record of the run's last file or preview.
// rls-arming: ok owner reads the export's audit record.
pub async fn last_export(h: &Harness) -> serde_json::Value {
    sqlx::query_scalar(
        "SELECT after_snap FROM audit_events WHERE org_id = $1 \
            AND action = 'payroll_run.bank_transfer.export' ORDER BY created_at DESC, id DESC LIMIT 1",
    )
    .bind(h.org.as_uuid())
    .fetch_one(&h.pool)
    .await
    .unwrap()
}
