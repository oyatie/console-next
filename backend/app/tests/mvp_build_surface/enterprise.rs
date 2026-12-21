// SPDX-License-Identifier: LicenseRef-Proprietary
//! Cross-check the configured inventory on the actual default router. A mounted
//! private operation challenges an unauthenticated request before reading a body.
use super::{CONFIGURED_ROUTE_SURFACES, TestError};
use axum::{Router, body::Body};
use http::{Request, StatusCode};
use std::collections::BTreeSet;
use tower::ServiceExt;

pub(super) async fn check(app: &Router) -> Result<(), TestError> {
    let paths = CONFIGURED_ROUTE_SURFACES
        .iter()
        .flat_map(|surface| surface.paths.iter().copied())
        .collect::<BTreeSet<_>>();
    let probes = [
        ("GET", "/api/v1/org-units"),
        ("GET", "/api/v1/employees"),
        ("POST", "/api/v1/employees/setup-deletes"),
        ("GET", "/api/v1/employees/bulk-jobs"),
        ("GET", "/api/v1/employees/bulk-jobs/{job_id}/items"),
        ("POST", "/api/v1/employees/bulk-jobs/{job_id}/stop"),
        ("GET", "/api/v1/attendance/closes/preflight"),
        ("GET", "/api/v1/attendance/closes"),
        ("POST", "/api/v1/attendance/closes"),
        ("POST", "/api/v1/attendance/closes/{close_id}/amendments"),
        ("GET", "/api/v2/me/leave"),
        ("GET", "/api/v1/approvals"),
        ("POST", "/api/v1/approvals/{id}/decision"),
        ("GET", "/api/v1/payroll/runs"),
        ("GET", "/api/v1/payroll/runs/{id}"),
        ("GET", "/api/v1/payroll/runs/{id}/close-preflight"),
        ("GET", "/api/v1/payroll/runs/{id}/retro-adjustments"),
        ("POST", "/api/v1/payroll/runs/{id}/retro-adjustments"),
        ("GET", "/api/v1/payroll/runs/{id}/provisional-settlement"),
        ("GET", "/api/v1/payroll/runs/{id}/wage-ledger"),
        ("GET", "/api/v1/payroll/runs/{id}/bank-transfer-export"),
        ("POST", "/api/v1/payroll/runs/{id}/submit"),
        ("POST", "/api/v1/payroll/runs/{id}/issue-payslips"),
        ("GET", "/api/v1/payroll/runs/{id}/payslip-delivery"),
        ("GET", "/api/v1/me/inbox-docs/{id}"),
    ];
    let mut gaps = Vec::new();
    for (method, path) in probes {
        if !paths.contains(path) {
            gaps.push(format!(
                "{path} is missing from the configured route inventory"
            ));
        }
        let id = uuid::Uuid::nil().to_string();
        let uri = path
            .replace("{id}", &id)
            .replace("{job_id}", &id)
            .replace("{close_id}", &id);
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .body(Body::empty())?;
        let response = app.clone().oneshot(request).await?;
        if response.status() != StatusCode::UNAUTHORIZED {
            gaps.push(format!("{method} {path} returned {}", response.status()));
        }
    }
    eprintln!(
        "{} configured surfaces, {} paths, {} authentication probes",
        CONFIGURED_ROUTE_SURFACES.len(),
        paths.len(),
        probes.len()
    );
    assert!(gaps.is_empty(), "{gaps:#?}");
    Ok(())
}
