//! The IMPORT-2 harness: workbooks as typed grids staged through the real
//! any-layout parse, a test vault, and the BW-10 dry run / apply on the
//! runtime and leave-command pools.

use std::collections::BTreeMap;
use std::sync::Arc;

use console_hr_adapter_postgres::HrError;
use console_hr_adapter_postgres::import::sheet::SheetContext;
use console_hr_adapter_postgres::import::types::{
    EmployeeImportApplyRequest, EmployeeImportDryRunSummary, EmployeeImportPreviewResponse,
    EmployeeImportReport, ImportDryRunRequest, XlsxUpload,
};
use console_hr_adapter_postgres::import::workbook::parse_workbook;
use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_hr_domain::import::grid::{Cell, GridRow, GridSheet};
use console_hr_domain::import::plan::Decisions;
use console_inbox_adapter_postgres::PgInboxStore;
use console_leave_adapter_postgres::PgLeaveStore;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use time::macros::date;
use uuid::Uuid;

use crate::fixture::{Fixture, fixture};

/// The process's apply driver slots, shared by every test in this binary: a test waits here for
/// one around each apply or rollback it drives, instead of being shed with 503 `import_apply_busy`.
static DRIVER_SLOTS: tokio::sync::Semaphore =
    tokio::sync::Semaphore::const_new(console_hr_adapter_postgres::import::apply_job::MAX_DRIVERS);

/// Runs `drive`, which takes one driver slot, while holding one of [`DRIVER_SLOTS`].
pub async fn with_driver_slot<F: std::future::Future>(drive: F) -> F::Output {
    let _slot = DRIVER_SLOTS.acquire().await.unwrap();
    drive.await
}

#[path = "../support/confirmed_mapping.rs"]
mod confirmation;
#[path = "../support/synthetic_identity.rs"]
pub mod synthetic_identity;

#[path = "../support/mirror_vault.rs"]
mod mirror_vault;
pub use mirror_vault::MirrorVault;

/// A sheet from `(row, column, text)` cells, 0-based; a text of digits only
/// becomes a number cell, as Excel stores it.
pub fn grid(name: &str, cells: &[(u32, u32, &str)]) -> GridSheet {
    let mut rows: Vec<GridRow> = Vec::new();
    for (row, col, text) in cells {
        let cell = match text.parse::<i64>() {
            Ok(n) if !text.starts_with('0') => Cell::Float(n as f64),
            _ => Cell::Text((*text).into()),
        };
        match rows.iter_mut().find(|r| r.index == *row) {
            Some(r) => r.cells.push((*col, cell)),
            None => rows.push(GridRow {
                index: *row,
                cells: vec![(*col, cell)],
            }),
        }
    }
    rows.sort_by_key(|r| r.index);
    GridSheet {
        hidden_columns: Vec::new(),
        name: name.into(),
        rows,
    }
}

/// A header row then data rows, left to right from column A.
pub fn table(name: &str, header_row: u32, rows: &[&[&str]]) -> GridSheet {
    let cells: Vec<(u32, u32, &str)> = rows
        .iter()
        .enumerate()
        .flat_map(|(r, cells)| {
            cells
                .iter()
                .enumerate()
                .filter(|(_, t)| !t.is_empty())
                .map(move |(c, t)| (header_row + r as u32, c as u32, *t))
        })
        .collect();
    grid(name, &cells)
}

pub struct Importer {
    pub f: Fixture,
    pub store: PgLeaveStore,
    pub owner: PgPool,
    /// Give named rows of a sheet that says nothing about identity a made-up registration
    /// number ([`synthetic_identity`]); `false` uploads the sheets exactly as written.
    pub add_identity: bool,
}

pub async fn importer(pool: PgPool) -> Importer {
    let options = pool.connect_options().as_ref().clone();
    let command = PgPoolOptions::new()
        .max_connections(2)
        .after_connect(|conn, _| {
            Box::pin(async move {
                sqlx::query("SET ROLE console_leave_cmd")
                    .execute(conn)
                    .await
                    .map(|_| ())
            })
        })
        .connect_with(options)
        .await
        .unwrap();
    let mut f = fixture(pool.clone()).await;
    f.hr = (f.hr.with_rrn_vault(Some(Arc::new(MirrorVault))))
        .with_org_units(crate::entity_fixture::port());
    let store = PgLeaveStore::new(f.rt.clone(), Arc::new(PgInboxStore::new(f.rt.clone())))
        .with_leave_command_pool(command);
    Importer {
        f,
        store,
        owner: pool,
        add_identity: true,
    }
}

impl Importer {
    pub fn org(&self) -> Uuid {
        *self.f.principal.org_id.as_uuid()
    }

    /// Parses `sheets` like the preview route and stages the run.
    pub async fn preview(
        &self,
        file: &str,
        sheets: &[GridSheet],
        mapping: &WorkbookMappingRequest,
    ) -> Result<EmployeeImportPreviewResponse, HrError> {
        let period = Some((date!(2026 - 10 - 01), date!(2026 - 10 - 31)));
        self.preview_for(file, sheets, mapping, period).await
    }

    /// [`Self::preview`] with the upload's pay period (W12: a roster has none).
    pub async fn preview_for(
        &self,
        file: &str,
        sheets: &[GridSheet],
        mapping: &WorkbookMappingRequest,
        period: Option<(time::Date, time::Date)>,
    ) -> Result<EmployeeImportPreviewResponse, HrError> {
        let memory = self
            .f
            .hr
            .import_column_memory(self.f.principal.org_id)
            .await?;
        let sheets = &self.identified(sheets);
        let mapping = confirmation::confirmed_mapping(sheets, &memory, mapping);
        self.preview_unconfirmed_for(file, sheets, &mapping, period)
            .await
    }

    /// The actual upload path, without the fixture's explicit column confirmation.
    pub async fn preview_unconfirmed(
        &self,
        file: &str,
        sheets: &[GridSheet],
        mapping: &WorkbookMappingRequest,
    ) -> Result<EmployeeImportPreviewResponse, HrError> {
        self.preview_unconfirmed_for(
            file,
            &self.identified(sheets),
            mapping,
            Some((date!(2026 - 10 - 01), date!(2026 - 10 - 31))),
        )
        .await
    }

    pub async fn preview_unconfirmed_for(
        &self,
        file: &str,
        sheets: &[GridSheet],
        mapping: &WorkbookMappingRequest,
        period: Option<(time::Date, time::Date)>,
    ) -> Result<EmployeeImportPreviewResponse, HrError> {
        let memory = self
            .f
            .hr
            .import_column_memory(self.f.principal.org_id)
            .await?;
        let ctx = SheetContext {
            filename: file,
            org: self.org(),
            vault: Some(&MirrorVault),
        };
        let parsed = parse_workbook(&ctx, sheets, &memory, mapping)?;
        let upload = XlsxUpload {
            filename: file.into(),
            bytes: Vec::new(),
            mapping: None,
            pay_period_start: period.map(|p| p.0),
            pay_period_end: period.map(|p| p.1),
        };
        self.f
            .hr
            .preview_import(self.f.principal.clone(), upload, "b".repeat(64), parsed)
            .await
    }

    pub fn identified(&self, sheets: &[GridSheet]) -> Vec<GridSheet> {
        if self.add_identity {
            synthetic_identity::all(sheets)
        } else {
            sheets.to_vec()
        }
    }

    pub async fn dry_run(&self, run: Uuid, decisions: Decisions) -> EmployeeImportDryRunSummary {
        self.try_dry_run(run, decisions).await.unwrap()
    }

    pub async fn try_dry_run(
        &self,
        run: Uuid,
        decisions: Decisions,
    ) -> Result<EmployeeImportDryRunSummary, HrError> {
        self.f
            .hr
            .dry_run_import(
                self.f.principal.clone(),
                run,
                ImportDryRunRequest { decisions },
            )
            .await
    }

    pub async fn apply(&self, run: Uuid, digest: &str) -> Result<EmployeeImportReport, HrError> {
        // On the heap: inline, every step of a test that nests this one holds the whole import on its stack again.
        let import = Box::pin(self.f.hr.apply_import(
            self.f.principal.clone(),
            self.store.clone(),
            run,
            EmployeeImportApplyRequest {
                dry_run_digest: digest.into(),
                skip_unresolved: false,
            },
        ));
        with_driver_slot(import).await
    }

    /// Preview with no mapping, dry run with `decisions`, apply.
    pub async fn load(
        &self,
        file: &str,
        sheets: &[GridSheet],
        decisions: Decisions,
    ) -> EmployeeImportReport {
        let run = self
            .preview(file, sheets, &WorkbookMappingRequest::default())
            .await
            .unwrap()
            .run_id;
        let plan = self.dry_run(run, decisions).await;
        assert_eq!(plan.review.blocking, 0, "{:?}", plan.review.items);
        self.apply(run, &plan.dry_run_digest).await.unwrap()
    }

    /// `(id, employee number, status)` by name (names are unique in these tests).
    pub async fn person(&self, name: &str) -> (Uuid, Option<String>, String) {
        sqlx::query_as(
            "SELECT id, employee_number, employment_status FROM employees \
             WHERE org_id = $1 AND name = $2",
        )
        .bind(self.org())
        .bind(name)
        .fetch_one(&self.owner)
        .await
        .unwrap()
    }

    /// An ACTIVE department of this tenant named `name` (W03).
    pub async fn unit(&self, name: &str) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query("INSERT INTO org_units (org_id, id) VALUES ($1, $2)")
            .bind(self.org())
            .bind(id)
            .execute(&self.owner)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO org_unit_revisions \
             (org_id, org_unit_id, version, command_id, actor_id, payload_digest, attributes, receipt) \
             VALUES ($1, $2, 1, gen_random_uuid(), $3, decode(repeat('00', 32), 'hex'), \
                     jsonb_build_object('name', $4::TEXT, 'kind', 'department'), '{}'::jsonb)",
        )
        .bind(self.org())
        .bind(id)
        .bind(*self.f.principal.user_id.as_uuid())
        .bind(name)
        .execute(&self.owner)
        .await
        .unwrap();
        id
    }

    /// The tenant has gone live: an unsettled row is asked about first and keeps the apply
    /// closed, where in setup it is held and the rest apply.
    pub async fn operating(&self) {
        sqlx::query("UPDATE tenant_phase SET phase = 'OPERATING' WHERE org_id = $1")
            .bind(self.org())
            .execute(&self.owner)
            .await
            .unwrap();
    }

    pub async fn count(&self, sql: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
            .bind(self.org())
            .fetch_one(&self.owner)
            .await
            .unwrap()
    }
}

/// The mapping a person confirms for `sheets` as detected.
pub fn confirmed(
    sheets: &[GridSheet],
    memory: &BTreeMap<String, Option<String>>,
) -> WorkbookMappingRequest {
    confirmation::confirmed_mapping(sheets, memory, &WorkbookMappingRequest::default())
}

pub fn decisions() -> Decisions {
    Decisions::default()
}

/// The answer that a row naming someone like a person on file is a new person.
pub fn as_new(source_key: &str) -> Decisions {
    let mut answers = decisions();
    let new = console_hr_domain::import::plan::IdentityPick { employee_id: None };
    answers.identity.insert(source_key.into(), new);
    answers
}

pub fn map<V: Clone>(pairs: &[(&str, V)]) -> BTreeMap<String, V> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect()
}
