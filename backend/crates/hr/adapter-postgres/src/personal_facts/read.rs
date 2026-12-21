//! `GET /employees/{id}/personal-facts`: the personal details extras HR holds
//! for one employee. Personal data a directory reader does not see, so the
//! read needs `employee_directory_manage` and leaves an access log row like
//! the detail read. The REST layer turns `photo.object_key` into a
//! short-lived presigned GET; the key itself is never serialized.

use console_hr_domain::profile::mask::RevealField;
use console_platform_authz::{Feature, Principal};
use console_platform_db::with_audits;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::Row;
use time::OffsetDateTime;
use uuid::Uuid;

use super::store::load_in_tx;
use crate::authz::{authorize_hr_person, hr_reach};
use crate::directory::access_log::{DirectoryAccess, access_event, actor_employee_id};
use crate::{HrError, HrService};

#[derive(Debug, Serialize)]
pub struct PersonalPhoto {
    pub upload_id: Uuid,
    pub content_type: String,
    /// A short-lived presigned GET, filled by the REST layer; null when
    /// object storage is not configured.
    pub url: Option<String>,
    #[serde(skip)]
    pub object_key: String,
}

#[derive(Debug, Serialize)]
pub struct CountryOption {
    pub code: String,
    pub label_ko: String,
    pub label_en: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub search_terms: String,
}

#[derive(Debug, Serialize)]
pub struct PersonalFactsResponse {
    pub employee_id: Uuid,
    /// The employee's version: send it as `expected_updated_at` with the
    /// `PATCH /employees/{id}` that corrects these items.
    #[serde(with = "console_kernel_core::timestamp")]
    pub updated_at: OffsetDateTime,
    pub name_hanja: Option<String>,
    pub name_en: Option<String>,
    /// ISO 3166-1 alpha-2; null = not entered.
    pub nationality: Option<String>,
    /// Active official reference options for the nationality editor.
    pub countries: Vec<CountryOption>,
    /// The reveal mask; only the governed reveal returns the email itself.
    pub personal_email: Option<String>,
    /// `[{name, relation, phone}]`; null = not entered.
    pub emergency_contacts: Value,
    pub photo: Option<PersonalPhoto>,
    /// Group hire date (service start date), `YYYY-MM-DD`.
    pub group_service_start_date: Option<String>,
    /// Residence status code (`E-9`); null = not entered.
    pub residence_status: Option<String>,
    /// Residence statuses in force, for the editor.
    pub residence_statuses: Vec<ResidenceStatusOption>,
    pub first_hire_date: Option<String>,
    pub leave_base_date: Option<String>,
    /// `HIRE_DATE` or `FISCAL_YEAR`.
    pub leave_settlement_basis: Option<String>,
    pub work_arrangement: Option<String>,
    /// Qualification names; null = not entered.
    pub qualifications: Option<Vec<String>>,
    pub severance_interim_date: Option<String>,
    /// Whether a salary bank account is on file; HR or the employee records it, never its number.
    pub bank_account_registered: bool,
}

#[derive(Debug, Serialize)]
pub struct ResidenceStatusOption {
    pub code: String,
    pub label_ko: String,
    pub label_en: String,
}

#[derive(sqlx::FromRow, Serialize)]
struct EmergencyContact {
    name: String,
    relation: String,
    phone: String,
    contact_notified: bool,
    basis: Option<String>,
    recorded_by: Uuid,
    recorded_by_name: Option<String>,
    #[serde(with = "console_kernel_core::timestamp")]
    recorded_at: OffsetDateTime,
}

impl HrService {
    pub async fn personal_facts(
        &self,
        principal: Principal,
        employee_id: Uuid,
    ) -> Result<PersonalFactsResponse, HrError> {
        hr_reach(&principal, Feature::EmployeeDirectoryManage)?;
        let org = principal.org_id;
        let org_uuid = *org.as_uuid();
        with_audits::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                authorize_hr_person(
                    tx,
                    &principal,
                    Feature::EmployeeDirectoryManage,
                    employee_id,
                )
                .await?;
                let updated_at: OffsetDateTime = sqlx::query_scalar(
                    "SELECT updated_at FROM employees WHERE org_id = $1 AND id = $2",
                )
                .bind(org_uuid)
                .bind(employee_id)
                .fetch_optional(tx.as_mut())
                .await?
                .ok_or_else(|| {
                    HrError::from_kernel(console_kernel_core::KernelError::not_found(
                        "employee was not found in this organization",
                    ))
                })?;
                let row = load_in_tx(tx, org_uuid, employee_id).await?;
                let countries = sqlx::query_as::<_, (String, String, String, String)>(
                    "SELECT code, label_ko, label_en, search_terms FROM country_code_versions \
                     WHERE valid_from <= CURRENT_DATE AND (valid_to IS NULL OR CURRENT_DATE < valid_to) \
                     ORDER BY code",
                ).fetch_all(tx.as_mut()).await?.into_iter()
                    .map(|(code, label_ko, label_en, search_terms)| CountryOption { code, label_ko, label_en, search_terms }).collect();
                let residence_statuses = sqlx::query_as::<_, (String, String, String)>(
                    "SELECT code, label_ko, label_en FROM residence_status_versions \
                     WHERE valid_from <= CURRENT_DATE AND (valid_to IS NULL OR CURRENT_DATE < valid_to) \
                     ORDER BY code",
                ).fetch_all(tx.as_mut()).await?.into_iter()
                    .map(|(code, label_ko, label_en)| ResidenceStatusOption { code, label_ko, label_en }).collect();
                let photo = match row.photo.as_deref().map(Uuid::parse_str) {
                    Some(Ok(upload_id)) => {
                        let found = sqlx::query(
                            "SELECT object_key, content_type FROM employee_photo_uploads \
                             WHERE org_id = $1 AND id = $2",
                        )
                        .bind(org_uuid)
                        .bind(upload_id)
                        .fetch_one(tx.as_mut())
                        .await?;
                        Some(PersonalPhoto {
                            upload_id,
                            content_type: found.try_get("content_type")?,
                            url: None,
                            object_key: found.try_get("object_key")?,
                        })
                    }
                    _ => None,
                };
                let contacts: Vec<EmergencyContact> = sqlx::query_as(
                    "SELECT c.name, c.relation, c.phone_e164 AS phone, \
                     c.contact_notified, c.basis, c.created_by AS recorded_by, \
                     u.display_name AS recorded_by_name, c.created_at AS recorded_at \
                     FROM employee_emergency_contacts c \
                     LEFT JOIN person_accounts_current u ON u.org_id = c.org_id AND u.id = c.created_by \
                     WHERE c.org_id = $1 AND c.employee_id = $2 AND c.voided_at IS NULL ORDER BY c.seq",
                )
                .bind(org_uuid)
                .bind(employee_id)
                .fetch_all(tx.as_mut())
                .await?;
                let bank_account_registered: bool = sqlx::query_scalar(
                    "SELECT COALESCE((SELECT bank_account_registered FROM employee_personal_facts \
                     WHERE org_id = $1 AND employee_id = $2), false)",
                )
                .bind(org_uuid)
                .bind(employee_id)
                .fetch_one(tx.as_mut())
                .await?;
                let me = actor_employee_id(tx, &principal).await?;
                let event = access_event(
                    &principal,
                    DirectoryAccess::Detail,
                    &[employee_id],
                    me,
                    json!({ "view": "personal_facts" }),
                )?;
                let response = PersonalFactsResponse {
                    employee_id,
                    updated_at,
                    name_hanja: row.name_hanja,
                    name_en: row.name_en,
                    nationality: row.nationality,
                    countries,
                    personal_email: row
                        .personal_email
                        .map(|email| RevealField::PersonalEmail.masked(&email)),
                    emergency_contacts: if contacts.is_empty() {
                        Value::Null
                    } else {
                        serde_json::to_value(contacts)
                            .map_err(|error| sqlx::Error::Protocol(error.to_string()))?
                    },
                    photo,
                    group_service_start_date: row.group_service_start_date,
                    residence_status: row.residence_status,
                    residence_statuses,
                    first_hire_date: row.first_hire_date,
                    leave_base_date: row.leave_base_date,
                    leave_settlement_basis: row.leave_settlement_basis,
                    work_arrangement: row.work_arrangement,
                    qualifications: row
                        .qualifications
                        .as_deref()
                        .and_then(|json| serde_json::from_str(json).ok()),
                    severance_interim_date: row.severance_interim_date,
                    bank_account_registered,
                };
                Ok((response, vec![event]))
            })
        })
        .await
    }
}
