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

const HEADERS: [&str; 5] = ["성명", "입사일", "고용형태", "주민등록번호", "퇴사일"];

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
    planned_table(pool, org, ops, "c", (0..people).map(person).collect()).await
}

fn person(n: u32) -> Vec<String> {
    vec![
        format!("김일{n}"),
        "2024-03-04".into(),
        "정규직".into(),
        // Made up, with a failing check digit (citizen numbers are not held to one).
        format!("850315-{}", 2_000_029 + n),
    ]
}

/// The day the person of [`planned`] left, by a second list.
pub(super) const LEAVES: &str = "2026-06-30";

/// The person of [`planned`] again, once that run is applied, with the day they left.
pub(super) async fn planned_again(pool: &PgPool, org: Uuid, ops: UserId) -> Out<(Uuid, String)> {
    let mut row = person(0);
    row.push(LEAVES.into());
    planned_table(pool, org, ops, "d", vec![row]).await
}

/// A staged and dry-run list of `rows`, whose content differs from another's by `mark`.
async fn planned_table(
    pool: &PgPool,
    org: Uuid,
    ops: UserId,
    mark: &str,
    rows: Vec<Vec<String>>,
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
        rows: std::iter::once(HEADERS.map(str::to_owned).to_vec())
            .chain(rows)
            .map(|row| row.iter().map(|cell| text(cell)).collect::<Vec<_>>())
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
        &serde_json::from_value::<WorkbookMappingRequest>(serde_json::json!({"sheets": {"명부": {"header_row": 1, "columns": {"A": "name", "B": "hire_date", "C": "employment_type", "D": "rrn", "E": "exit_date"}, "exit_day": {"E": "last_day"}}}})).unwrap(),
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
        .preview_import(principal.clone(), upload, mark.repeat(64), parsed)
        .await
        .map_err(|x| x.message)?
        .run_id;
    let plan = rt
        .dry_run_import(principal, run, ImportDryRunRequest::default())
        .await
        .map_err(|x| x.message)?;
    Ok((run, plan.dry_run_digest))
}
