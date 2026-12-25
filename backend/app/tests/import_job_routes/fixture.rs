// SPDX-License-Identifier: LicenseRef-Proprietary
use std::collections::{BTreeMap, BTreeSet};

use console_hr_adapter_postgres::HrService;
use console_hr_adapter_postgres::import::sheet::SheetContext;
use console_hr_adapter_postgres::import::types::{ImportDryRunRequest, XlsxUpload};
use console_hr_adapter_postgres::import::workbook::parse_workbook;
use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_hr_domain::import::grid::{Cell, GridRow, GridSheet};
use console_kernel_core::{BranchScope, OrgId, UserId};
use console_platform_authz::{Principal, Role};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

#[path = "../../../crates/hr/adapter-postgres/tests/support/mirror_vault.rs"]
mod mirror_vault;

pub(super) type Out<T> = Result<T, String>;

pub(super) fn e<E: std::fmt::Display>(error: E) -> String {
    error.to_string()
}

pub(super) fn code(body: &Value) -> &str {
    body["error"]["code"].as_str().unwrap_or_default()
}

/// A roster staged and dry-run through the service: `(run, digest)`.
pub(super) async fn planned(pool: &PgPool, org: Uuid, ops: UserId) -> Out<(Uuid, String)> {
    planned_people(pool, org, ops, 1).await
}

/// [`planned`] with that many people.
pub(super) async fn planned_people(
    pool: &PgPool,
    org: Uuid,
    ops: UserId,
    people: u32,
) -> Out<(Uuid, String)> {
    let rt = HrService::new(pool.clone());
    let principal = Principal::new(
        ops,
        OrgId::from_uuid(org),
        BTreeSet::from([Role::SuperAdmin]),
        BranchScope::All,
    );
    let text = |t: &str| Cell::Text(t.into());
    let sheet = GridSheet {
        hidden_columns: Vec::new(),
        name: "명부".into(),
        rows: std::iter::once(["성명", "입사일", "고용형태", "주민등록번호"].map(text))
            .chain((0..people).map(|n| {
                [
                    text(&format!("김일{n}")),
                    text("2024-03-04"),
                    text("정규직"),
                    // Made up, with a failing check digit (citizen numbers are not held to one).
                    text(&format!("850315-{}", 2_000_029 + n)),
                ]
            }))
            .zip(0..)
            .map(|(cells, index)| GridRow {
                index,
                cells: (0..).zip(cells).collect(),
            })
            .collect(),
    };
    let ctx = SheetContext {
        filename: "a.xlsx",
        org,
        vault: Some(&mirror_vault::MirrorVault),
    };
    let parsed = parse_workbook(
        &ctx,
        &[sheet],
        &BTreeMap::new(),
        &serde_json::from_value::<WorkbookMappingRequest>(serde_json::json!({"sheets": {"명부": {"header_row": 1, "columns": {"A": "name", "B": "hire_date", "C": "employment_type", "D": "rrn"}}}})).unwrap(),
    )
    .map_err(|x| x.message)?;
    let upload = XlsxUpload {
        filename: "a.xlsx".into(),
        bytes: Vec::new(),
        mapping: None,
        pay_period_start: None,
        pay_period_end: None,
    };
    let run = rt
        .preview_import(principal.clone(), upload, "c".repeat(64), parsed)
        .await
        .map_err(|x| x.message)?
        .run_id;
    let plan = rt
        .dry_run_import(principal, run, ImportDryRunRequest::default())
        .await
        .map_err(|x| x.message)?;
    Ok((run, plan.dry_run_digest))
}
