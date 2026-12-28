//! `GET /employees/export.csv`: the list's filtered rows as the standard CSV, headed and
//! worded as the import form, so the file reads in Excel and loads again
//! (UTF-8 BOM for Excel, formula neutralisation), with its download purpose
//! logged before the first byte (INF-02, GOV-PEO-1; Notice 2023-6 §8②), then
//! streamed with no row cap (PEOPLE-B).

use std::sync::LazyLock;

use console_hr_domain::import::form::{form_option_word, korean_heading};
use console_kernel_core::BranchScope;
use console_platform_authz::{Feature, Principal};
use console_platform_db::{with_audits, with_org_snapshot};
use futures::channel::{mpsc, oneshot};
use futures::{StreamExt, TryStreamExt};
use http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

use crate::authz::{HrReach, Tier, hr_reach_in};
use crate::clock::today_kst;
use crate::directory::access_log::{DirectoryAccess, access_event, actor_employee_id};
use crate::directory::read_as_of;
use crate::directory::read_export_columns::ExportColumns;
use crate::directory::read_export_record::{filter_words, is_file_name};
use crate::directory::read_export_register::ExportLayout;
use crate::directory::read_export_turns::{hand_over, own_turn};
use crate::directory::read_filters::{
    EmployeeListFilters, EmployeeListQuery, counted_employees, push_filtered_from,
};
use crate::directory::read_sort::RosterPaging;
use crate::file_passkey::{FilePasskey, or_logged};
use crate::{HrError, HrService};

pub const EMPLOYEE_EXPORT_FILE_NAME: &str = "employees-standard.csv";

/// The download purpose codes (governance design S6).
// a fixed list until GOV-RC-1 ships the `export_purpose` reason
// domain; then validate against that domain instead.
pub const EXPORT_PURPOSES: &[&str] = &[
    "AUTHORITY_SUBMISSION",
    "AUDIT_RESPONSE",
    "INTERNAL_REVIEW",
    "DISPUTE_RESPONSE",
    "DATA_SUBJECT_REQUEST",
    "OTHER",
];

/// The import field of each column, which is also its name in the SELECT.
const CSV_COLUMNS: [&str; 12] = [
    "name",
    "employee_number",
    "company",
    "workplace",
    "org_unit",
    "job",
    "position",
    "employment_type",
    "hire_date",
    "employment_status",
    "exit_date",
    "leave_remaining",
];
pub(crate) static CSV_HEADER: LazyLock<String> = LazyLock::new(|| {
    let headings = CSV_COLUMNS.map(|column| korean_heading(column).unwrap_or(column));
    format!("{}\r\n", headings.join(","))
});
pub(crate) const EXPORT_SELECT: &str = concat!(
    "SELECT ",
    crate::export_name_sql!(company, "entity_today()"),
    " AS company, e.name, e.employee_number, e.org_unit, ",
    crate::export_name_sql!(workplace, "entity_today()"),
    " AS workplace, p.employment_type, e.job, e.position, to_char(e.hire_on, 'YYYY-MM-DD') AS hire_date, to_char(e.exit_on, 'YYYY-MM-DD') AS exit_date, entity_employment_status_on(entity_today(), e.hire_on, e.exit_on, e.employment_status) AS employment_status, \
    e.leave_remaining::TEXT AS leave_remaining"
);
/// Rows are sent in chunks of about this many bytes.
const CHUNK_BYTES: usize = 64 * 1024;

#[derive(Default, Deserialize)]
pub struct ExportPurposeQuery {
    pub export_purpose: Option<String>,
    /// `standard` (default) or `register` (worker register columns).
    pub layout: Option<String>,
    /// The standard layout's columns by key, in this order; without them, the import form's.
    pub columns: Option<String>,
    /// The file the client makes of the chosen columns, for the download's record.
    pub file_name: Option<String>,
    /// People ticked off an otherwise whole selection, as `ids`.
    pub exclude_ids: Option<String>,
    /// For the columns only an editor reads.
    #[serde(skip)]
    pub passkey: FilePasskey,
}

/// The CSV body, in order; an `Err` ends the download early.
pub type CsvChunks = mpsc::Receiver<Result<String, HrError>>;

/// 422 `export_purpose_required`: no purpose, or one outside [`EXPORT_PURPOSES`].
pub fn export_purpose_required() -> HrError {
    HrError {
        errors: None,
        status: StatusCode::UNPROCESSABLE_ENTITY,
        code: "export_purpose_required",
        message: "export_purpose is required: AUTHORITY_SUBMISSION, AUDIT_RESPONSE, \
                  INTERNAL_REVIEW, DISPUTE_RESPONSE, DATA_SUBJECT_REQUEST or OTHER"
            .to_owned(),
        refusals: None,
    }
}

pub fn optional_row_text(row: &sqlx::postgres::PgRow, key: &str) -> Result<String, HrError> {
    Ok(row.try_get::<Option<String>, _>(key)?.unwrap_or_default())
}

pub fn csv_field(value: &str) -> String {
    let safe = neutralize_spreadsheet_formula(value);
    if safe.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", safe.replace('"', "\"\""))
    } else {
        safe
    }
}

pub fn neutralize_spreadsheet_formula(value: &str) -> String {
    if matches!(value.chars().next(), Some('=' | '+' | '-' | '@')) {
        format!("'{value}")
    } else {
        value.to_owned()
    }
}

/// `excel_export_logs.scope_key` as the reporting exports write it.
/// The export log's scope column: `ALL`, or the reach's nodes and branches.
pub(crate) fn scope_key(reach: &HrReach) -> String {
    let HrReach::Within { scope, branches } = reach else {
        return "ALL".to_owned();
    };
    let mut parts = Vec::new();
    let tagged = |tag: &str, ids: &[uuid::Uuid]| {
        ids.iter()
            .map(|id| format!("{tag}:{id}"))
            .collect::<Vec<_>>()
    };
    parts.extend(tagged("LE", &scope.entities));
    parts.extend(tagged("WP", &scope.workplaces));
    parts.extend(tagged("DEPT", &scope.units));
    if let Some(BranchScope::Branches(set)) = branches {
        parts.extend(set.iter().map(ToString::to_string));
    }
    parts.join(",")
}

/// The stated download purpose, or 422 `export_purpose_required` with the
/// refusal itself recorded, its details naming what was asked for (`view`).
pub(crate) async fn admitted_purpose(
    pool: &PgPool,
    principal: &Principal,
    given: Option<&str>,
    mut view: Value,
) -> Result<&'static str, HrError> {
    let given = given.map(str::trim);
    if let Some(purpose) = given.and_then(|given| EXPORT_PURPOSES.iter().find(|p| **p == given)) {
        return Ok(purpose);
    }
    view["code"] = json!("export_purpose_required");
    view["export_purpose_given"] = json!(given.is_some());
    log_refusal(pool, principal, view).await?;
    Err(export_purpose_required())
}

/// The access log event of a download that was not given, in a transaction of its own.
pub(crate) async fn log_refusal(
    pool: &PgPool,
    principal: &Principal,
    view: Value,
) -> Result<(), HrError> {
    let access = match view["view"].as_str() {
        Some("employee_records") => DirectoryAccess::RecordDownloadRefused,
        _ => DirectoryAccess::DownloadRefused,
    };
    let refused = access_event(principal, access, &[], None, view)?;
    with_audits::<_, _, HrError>(pool, principal.org_id, move |_tx| {
        Box::pin(async move { Ok(((), vec![refused])) })
    })
    .await
}

/// The `excel_export_logs` row of one download of `rows` rows; its id.
pub(crate) async fn log_export(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    kind: &str,
    scope_key: &str,
    file_name: &str,
    rows: usize,
    purpose: &str,
) -> Result<Uuid, HrError> {
    let log_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO excel_export_logs (id, org_id, actor, scope_key, export_kind, \
         export_date, file_name, source_notes, export_purpose) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(log_id)
    .bind(*principal.org_id.as_uuid())
    .bind(*principal.user_id.as_uuid())
    .bind(scope_key)
    .bind(kind)
    .bind(today_kst())
    .bind(file_name)
    .bind(json!([{ "row_count": rows }]))
    .bind(purpose)
    .execute(tx.as_mut())
    .await?;
    Ok(log_id)
}

pub(crate) fn push_csv_row(csv: &mut String, row: &sqlx::postgres::PgRow) -> Result<(), HrError> {
    for (index, column) in CSV_COLUMNS.iter().enumerate() {
        if index > 0 {
            csv.push(',');
        }
        let value = optional_row_text(row, column)?;
        let word = match *column {
            "employment_status" | "employment_type" => {
                form_option_word(column, &value).unwrap_or_default()
            }
            _ => &value,
        };
        csv.push_str(&csv_field(word));
    }
    csv.push_str("\r\n");
    Ok(())
}

impl HrService {
    /// Validates the purpose, commits the `excel_export_logs` row and its
    /// access log event, then streams the CSV from the same immutable read
    /// snapshot. A missing or unknown purpose is refused, and the refusal is
    /// logged too.
    pub async fn export_employees_csv(
        &self,
        principal: Principal,
        query: EmployeeListQuery,
        purpose: ExportPurposeQuery,
    ) -> Result<(&'static str, CsvChunks), HrError> {
        // AX-5: the rows are where the reader holds export (the HR-basics
        // export level carries its view, so that reach is readable too).
        hr_reach_in(&principal, Feature::EmployeeDirectoryRead, Tier::Branch)?;
        let reach = hr_reach_in(&principal, Feature::ExcelDownload, Tier::Branch)?;
        let mut filters = EmployeeListFilters::from_query(&query, &principal.branch_scope)?
            .with_reach(reach)
            .without(purpose.exclude_ids.as_deref())?;
        let layout = ExportLayout::parse(purpose.layout.as_deref())?;
        read_as_of::validate_export_as_of(layout, filters.as_of)?;
        let mut columns = ExportColumns::parse(purpose.columns.as_deref(), &principal)?;
        if layout == ExportLayout::Register && columns.is_some() {
            return Err(HrError::validation(
                "columns are chosen for the standard layout only",
            ));
        }
        let chosen = columns.as_ref().map(|c| c.keys().join(","));
        let personal = layout == ExportLayout::Register
            || columns.as_ref().is_some_and(ExportColumns::personal);
        let file_name = match purpose.file_name.filter(|_| chosen.is_some()) {
            Some(name) if is_file_name(&name) => name,
            Some(_) => return Err(HrError::validation("file_name must be a plain file name")),
            None => layout.file_name().to_owned(),
        };
        let sort = RosterPaging::from_query(query.sort.as_deref(), None, None)?;
        // The register carries date of birth and the personal phone, which a
        // read-only reader never sees (`redact_for_reader`): its rows are the
        // people the reader both exports and edits.
        if layout == ExportLayout::Register {
            let edit = hr_reach_in(&principal, Feature::EmployeeDirectoryManage, Tier::Branch)?;
            filters = filters.within_edit(edit);
        }
        let org = principal.org_id;
        let passkey = purpose.passkey;
        let given = purpose.export_purpose.as_deref();
        let view = json!({ "view": "employee_directory" });
        let purpose = admitted_purpose(&self.pool, &principal, given, view).await?;

        let by = principal.clone();
        let file = chosen.as_deref().unwrap_or("register");
        let asked = file.split(',').collect::<Vec<_>>();
        let view =
            json!({ "view": "employee_directory", "export_purpose": purpose, "columns": asked });
        if personal {
            let given = passkey.expect(&["employees/export", file, purpose]);
            or_logged(given, &self.pool, &by, view.clone()).await?;
        }

        let turn = own_turn()?;
        let (sender, mut receiver) = mpsc::channel(4);
        let logged = filters.clone();
        let snapshot_principal = principal.clone();
        let (selected_subjects, selection) = oneshot::channel();
        let (ready, admitted) = oneshot::channel();
        let pool = self.pool.clone();
        tokio::spawn(async move {
            let _turn = turn;
            let mut failed = sender.clone();
            let streamed = with_org_snapshot::<_, _, HrError>(&pool, org, move |snapshot| {
                Box::pin(async move {
                    filters
                        .load_visibility(snapshot, &snapshot_principal, Feature::ExcelDownload)
                        .await?;
                    let mut selected = counted_employees("SELECT e.id", &filters);
                    selected.push(" ORDER BY e.id");
                    let subjects: Vec<Uuid> = selected
                        .build_query_scalar()
                        .fetch_all(snapshot.as_mut())
                        .await?;
                    if selected_subjects.send(subjects).is_err() || admitted.await.is_err() {
                        return Ok(());
                    }
                    if let Some(columns) = &mut columns {
                        columns.load(snapshot, &snapshot_principal).await?;
                    }
                    let table = Table {
                        layout,
                        columns,
                        sort,
                    };
                    stream_rows(snapshot, &filters, &table, sender).await
                })
            })
            .await;
            if let Err(error) = streamed {
                // Not awaited: this sender's own first piece always fits, also when nobody reads.
                let _ = failed.try_send(Err(error));
            }
        });
        let subjects = match selection.await {
            Ok(subjects) => subjects,
            Err(_) => {
                return Err(receiver
                    .next()
                    .await
                    .and_then(Result::err)
                    .unwrap_or_else(|| HrError::internal("export preparation failed")));
            }
        };
        let recorded = with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let file = chosen.as_deref().unwrap_or("register");
                if personal {
                    passkey.verify(tx, &principal, &["employees/export", file, purpose]).await?;
                }
                let rows = subjects.len();
                let scope = scope_key(&logged.reach);
                let log_id = log_export(
                    tx, &principal, "employee_directory", &scope, &file_name, rows, purpose,
                )
                .await?;
                let me = actor_employee_id(tx, &principal).await?;
                let mut details = json!({ "export_purpose": purpose, "row_count": rows, "export_log_id": log_id, "file_name": file_name });
                details["filter"] = filter_words(tx, &principal, &query, logged.excluded.len()).await?;
                if personal {
                    details["passkey_verified"] = json!(true);
                }
                if let Some(as_of) = logged.as_of {
                    details["as_of"] = json!(as_of.to_string());
                }
                if let Some(chosen) = chosen {
                    details["columns"] = json!(chosen.split(',').collect::<Vec<_>>());
                }
                let event = access_event(&principal, DirectoryAccess::Download, &subjects, me, details)?;
                Ok(((), vec![event]))
            })
        }).await;
        or_logged(recorded, &self.pool, &by, view).await?;
        // Commit the request-context audit before releasing this snapshot's bytes.
        let _ = ready.send(());
        Ok((layout.file_name(), receiver))
    }
}

/// What the file's rows are written as, and in which order.
struct Table {
    layout: ExportLayout,
    columns: Option<ExportColumns>,
    sort: RosterPaging,
}

/// Sends the BOM and header, then the rows in [`CHUNK_BYTES`] chunks. Stops
/// quietly when the client has gone (the receiver was dropped).
async fn stream_rows(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    filters: &EmployeeListFilters,
    table: &Table,
    mut sender: mpsc::Sender<Result<String, HrError>>,
) -> Result<(), HrError> {
    let mut query = sqlx::QueryBuilder::new("");
    let mut chunk = match &table.columns {
        Some(columns) => {
            columns.push_select(&mut query, filters.as_of);
            format!("\u{feff}{}\r\n", columns.keys().join(","))
        }
        None => {
            read_as_of::push_export_select(&mut query, table.layout, filters.as_of)?;
            format!("\u{feff}{}", table.layout.header())
        }
    };
    push_filtered_from(&mut query, filters);
    match &table.sort {
        RosterPaging::Keyset { sort, .. } => {
            sort.push_order_of(&mut query, filters.as_of.is_some())
        }
        RosterPaging::Offset(_) => {
            query.push(" ORDER BY e.company ASC, e.name ASC, e.source_sheet ASC, e.source_row ASC");
        }
    }
    let mut rows = query.build().fetch(tx.as_mut());
    while let Some(row) = rows.try_next().await? {
        match &table.columns {
            Some(columns) => columns.push_row(&mut chunk, &row)?,
            None => table.layout.push_row(&mut chunk, &row)?,
        }
        if chunk.len() >= CHUNK_BYTES && !hand_over(&mut sender, std::mem::take(&mut chunk)).await?
        {
            return Ok(());
        }
    }
    hand_over(&mut sender, chunk).await.map(drop)
}
