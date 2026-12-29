// SPDX-License-Identifier: LicenseRef-Proprietary
//! Which fields of the correction ledger a reader is served, as the read of each field itself decides.

use console_hr_domain::profile::mask::RevealField;
use serde_json::{Value, json};

use super::read::EmployeeCorrectionItem;

/// Directory fields visible on `GET /employees/{id}` to any `EmployeeDirectoryRead` caller.
const DIRECTORY_READ_FIELDS: &[&str] = &[
    "name",
    "employee_number",
    "job",
    "work_email",
    "hire_date",
    "exit_date",
    "employment_type",
    "contract_end_date",
    "position_id",
    "position",
    "worksite_name",
    "worksite_address",
    "grade_id",
    "job_title_id",
    "position_kind_id",
    "job_id",
    "job_family_id",
];

/// What a person is paid: the person-scoped read, and the payroll right as well.
const PAY_FIELDS: &[&str] = &["base_pay", "pay_unit"];

/// Personal and employment-fact fields whose dedicated reads require person-scoped
/// `EmployeeDirectoryManage` (`employment_facts`, `personal_facts`, manager detail view).
const PERSON_MANAGE_FIELDS: &[&str] = &[
    "id_type",
    "probation_end_date",
    "phone",
    "birth_date",
    "name_hanja",
    "name_en",
    "nationality",
    "personal_email",
    "emergency_contacts",
    "photo",
    "group_service_start_date",
    "bank_account_registered",
    "residence_status",
    "residence_end_date",
    "first_hire_date",
    "leave_base_date",
    "leave_settlement_basis",
    "work_arrangement",
    "qualifications",
    "severance_interim_date",
];

/// Worker-register fields whose dedicated read (`register_facts`) requires org-wide
/// `EmployeeDirectoryManage`.
const ORG_WIDE_MANAGE_FIELDS: &[&str] =
    &["sex", "address", "careers", "exit_reason", "register_note"];

/// Whether the worker register alone serves `field`; an address is opened on the person's card as well.
pub(crate) fn only_in_register(field: &str) -> bool {
    field != "address" && ORG_WIDE_MANAGE_FIELDS.contains(&field)
}

/// Caller access tiers for the corrections ledger, keyed to each field's dedicated-read gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CorrectionsReadAccess {
    /// Holds `EmployeeDirectoryManage` over this employee.
    pub person_manage: bool,
    /// Holds org-wide `EmployeeDirectoryManage`.
    pub org_wide_manage: bool,
    /// May read this person's pay.
    pub pay: bool,
    /// The record is the reader's own.
    pub own: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FieldGate {
    DirectoryRead,
    PersonManage,
    Pay,
    OrgWideManage,
}

fn field_gate(field: &str) -> Option<FieldGate> {
    if DIRECTORY_READ_FIELDS.contains(&field) {
        Some(FieldGate::DirectoryRead)
    } else if PERSON_MANAGE_FIELDS.contains(&field) {
        Some(FieldGate::PersonManage)
    } else if PAY_FIELDS.contains(&field) {
        Some(FieldGate::Pay)
    } else if ORG_WIDE_MANAGE_FIELDS.contains(&field) {
        Some(FieldGate::OrgWideManage)
    } else {
        None
    }
}

fn mask_reveal_value(reveal: RevealField, value: Value) -> Value {
    if value.is_null() {
        return value;
    }
    let text = value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned);
    Value::String(reveal.masked(&text))
}

/// Filters a correction entry against the caller's dedicated-read access tier.
/// Any field outside the caller's allow-list (or unknown to the allow-list) is redacted;
/// reveal-governed fields are served as their display masks.
pub(crate) fn project_for_access(
    mut item: EmployeeCorrectionItem,
    access: CorrectionsReadAccess,
) -> EmployeeCorrectionItem {
    let allowed = match field_gate(&item.field) {
        Some(FieldGate::DirectoryRead) => true,
        Some(FieldGate::PersonManage) => access.person_manage,
        Some(FieldGate::Pay) => access.person_manage && access.pay,
        // Nobody reads why their own employment ended.
        Some(FieldGate::OrgWideManage) if access.own && item.field == "exit_reason" => false,
        Some(FieldGate::OrgWideManage) => access.person_manage && access.org_wide_manage,
        None => false,
    };
    if !allowed {
        if item.before.is_some() {
            item.before = Some(json!(null));
        }
        item.after = json!(null);
        item.note = None;
        return item;
    }
    if let Some(reveal) = RevealField::from_column(&item.field) {
        item.before = item.before.map(|value| mask_reveal_value(reveal, value));
        item.after = mask_reveal_value(reveal, item.after);
    }
    item
}
