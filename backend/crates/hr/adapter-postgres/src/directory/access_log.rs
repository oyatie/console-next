//! Access log capture for HR reads of personal data (INF-02, amended by
//! GOV-PEO-1): the directory list, detail and export, exit cases, lifecycle
//! history and the org chart. The record itself is built by the shared
//! `console_platform_request_context::audit_context::access_log`; this module
//! names the HR task performed and resolves the reader's own employee record.

use console_kernel_core::AuditEvent;
use console_platform_authz::Principal;
use console_platform_request_context::audit_context::access_log::{self, AccessRecord};
use serde_json::{Value, json};
use sqlx::Postgres;
use uuid::Uuid;

use crate::HrError;

/// The task performed by an HR read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectoryAccess {
    /// List lookup: one row per list page, naming the subjects on it.
    List,
    /// Lookup: one employee's detail.
    Detail,
    /// Download: the CSV export, with its purpose.
    Download,
    /// A download refused before any byte (no or unknown purpose).
    DownloadRefused,
    /// One section of everybody's personnel cards, as a download.
    RecordDownload,
    RecordDownloadRefused,
    /// Exit case list lookup: one row per page, naming the employees on it.
    ExitCaseList,
    /// Exit case lookup: one case (target), its employee (subject).
    ExitCase,
    /// HR history lookup: one employee's lifecycle events.
    LifecycleHistory,
    /// Org chart lookup: the whole chart, recorded by its row count like a download.
    OrgChart,
    /// IMPORT-2: resident registration number viewing (the full number, with its reason).
    RrnReveal,
    RrnRecord,
    FieldReveal,
    PersonBindingReview,
    /// A salary bank account entered or replaced (never the number itself).
    BankAccountRecord,
}

impl DirectoryAccess {
    const fn action(self) -> &'static str {
        match self {
            Self::List => "employee.list_read",
            Self::Detail => "employee.read",
            Self::Download => "employee.export",
            Self::DownloadRefused => "employee.export_refused",
            Self::RecordDownload => "employee.record.export",
            Self::RecordDownloadRefused => "employee.record.export_refused",
            Self::ExitCaseList => "employee_exit_case.list_read",
            Self::ExitCase => "employee_exit_case.read",
            Self::LifecycleHistory => "employee.lifecycle_read",
            Self::OrgChart => "employee.org_chart_read",
            Self::RrnReveal => "employee.rrn_reveal",
            Self::RrnRecord => "employee.rrn_record",
            Self::FieldReveal => "employee.field_reveal",
            Self::PersonBindingReview => "person_binding_reviews.read",
            Self::BankAccountRecord => "employee.bank_account_record",
        }
    }

    const fn target_type(self) -> &'static str {
        match self {
            Self::ExitCaseList | Self::ExitCase => "employee_exit_case",
            Self::PersonBindingReview => "person_binding_review",
            _ => "employee",
        }
    }
}

/// The employee record linked to the reading account, if any.
pub async fn actor_employee_id(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    principal: &Principal,
) -> Result<Option<Uuid>, HrError> {
    Ok(
        sqlx::query_scalar("SELECT employee_id FROM users WHERE org_id = $1 AND id = $2")
            .bind(*principal.org_id.as_uuid())
            .bind(*principal.user_id.as_uuid())
            .fetch_optional(tx.as_mut())
            .await?
            .flatten(),
    )
}

/// The access log row of one employee's personnel card read as `view`.
pub async fn lookup_event(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    principal: &Principal,
    employee: Uuid,
    view: &str,
) -> Result<AuditEvent, HrError> {
    let me = actor_employee_id(tx, principal).await?;
    access_event(
        principal,
        DirectoryAccess::Detail,
        &[employee],
        me,
        json!({ "view": view }),
    )
}

/// One access log row. `target_id` is the employee id for a detail or
/// history read and `query` otherwise; `details` adds kind-specific fields
/// (export purpose, row count).
pub fn access_event(
    principal: &Principal,
    access: DirectoryAccess,
    subject_ids: &[Uuid],
    actor_employee: Option<Uuid>,
    details: Value,
) -> Result<AuditEvent, HrError> {
    let target_id = match (access, subject_ids) {
        (
            DirectoryAccess::Detail
            | DirectoryAccess::LifecycleHistory
            | DirectoryAccess::RrnReveal
            | DirectoryAccess::RrnRecord
            | DirectoryAccess::FieldReveal
            | DirectoryAccess::BankAccountRecord,
            [one],
        ) => one.to_string(),
        _ => "query".to_owned(),
    };
    access_event_on(
        principal,
        access,
        target_id,
        subject_ids,
        actor_employee,
        details,
    )
}

/// [`access_event`] with an explicit target (an exit case's id).
pub fn access_event_on(
    principal: &Principal,
    access: DirectoryAccess,
    target_id: String,
    subject_ids: &[Uuid],
    actor_employee: Option<Uuid>,
    details: Value,
) -> Result<AuditEvent, HrError> {
    let mut extra = json!({ "actor_employee_id": actor_employee });
    if let (Some(extra), Value::Object(details)) = (extra.as_object_mut(), details) {
        extra.extend(details);
    }
    access_log::access_event(
        principal,
        AccessRecord {
            action: access.action(),
            target_type: access.target_type(),
            target_id,
            subject_ids,
            reader_subject: actor_employee,
            details: extra,
        },
    )
    .map_err(HrError::from_kernel)
}

/// The access log of an import run's rows shown back (preview, dry-run): the
/// request's IP, session and principal type ride along. The rows are not
/// employees yet, so the counts ride in `after` instead of subject ids.
pub fn import_rows_event(
    principal: &Principal,
    action: &'static str,
    run_id: Uuid,
    after: Value,
) -> Result<AuditEvent, HrError> {
    import_event(principal, action, run_id.to_string(), &[], after)
}

/// The dry run's access record.
pub fn import_dry_run_event(
    principal: &Principal,
    run_id: Uuid,
    rows: &[console_hr_domain::import::plan::PlannedRow],
) -> Result<AuditEvent, HrError> {
    let people = rows
        .iter()
        .flat_map(|r| {
            r.employee_id
                .into_iter()
                .chain(r.candidates.iter().map(|c| c.employee_id))
        })
        .collect();
    let after = json!({ "run_id": run_id, "entity_type": "employee_hr" });
    import_people_event(principal, "data_import.dry_run", run_id, people, after)
}

/// The access record of an import's answer once its rows were looked up: the answer shows who a
/// row is, so every person on file it matched or offered as a candidate is a subject.
pub fn import_people_event(
    principal: &Principal,
    action: &'static str,
    run_id: Uuid,
    mut people: Vec<Uuid>,
    after: Value,
) -> Result<AuditEvent, HrError> {
    people.sort_unstable();
    people.dedup();
    import_event(principal, action, run_id.to_string(), &people, after)
}

fn import_event(
    principal: &Principal,
    action: &'static str,
    target_id: String,
    subject_ids: &[Uuid],
    details: Value,
) -> Result<AuditEvent, HrError> {
    let record = AccessRecord {
        action,
        target_type: "data_import_run",
        target_id,
        subject_ids,
        reader_subject: None,
        details,
    };
    access_log::access_event(principal, record)
        .map(|event| event.with_source(console_kernel_core::AuditSource::Import))
        .map_err(HrError::from_kernel)
}
