// SPDX-License-Identifier: LicenseRef-Proprietary
//! One employee's personal facts as stored text: what a correction compares,
//! the ledger's old value and the read.

use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use crate::HrError;

/// The items of one employee in their stored text form (the form
/// [`super::normalize`] returns).
#[derive(Debug, Default)]
pub struct PersonalRow {
    pub name_hanja: Option<String>,
    pub name_en: Option<String>,
    pub nationality: Option<String>,
    pub personal_email: Option<String>,
    pub emergency_contacts: Option<String>,
    pub photo: Option<String>,
    pub group_service_start_date: Option<String>,
    pub bank_account_registered: Option<String>,
    pub residence_status: Option<String>,
    pub residence_end_date: Option<String>,
    pub first_hire_date: Option<String>,
    pub leave_base_date: Option<String>,
    pub leave_settlement_basis: Option<String>,
    pub work_arrangement: Option<String>,
    pub qualifications: Option<String>,
    pub severance_interim_date: Option<String>,
}

impl PersonalRow {
    /// The stored value of an item, `None` when not entered.
    #[must_use]
    pub fn stored(&self, field: &str) -> Option<&str> {
        match field {
            "name_hanja" => self.name_hanja.as_deref(),
            "name_en" => self.name_en.as_deref(),
            "nationality" => self.nationality.as_deref(),
            "personal_email" => self.personal_email.as_deref(),
            "emergency_contacts" => self.emergency_contacts.as_deref(),
            "photo" => self.photo.as_deref(),
            "group_service_start_date" => self.group_service_start_date.as_deref(),
            "bank_account_registered" => self.bank_account_registered.as_deref(),
            "residence_status" => self.residence_status.as_deref(),
            "residence_end_date" => self.residence_end_date.as_deref(),
            "first_hire_date" => self.first_hire_date.as_deref(),
            "leave_base_date" => self.leave_base_date.as_deref(),
            "leave_settlement_basis" => self.leave_settlement_basis.as_deref(),
            "work_arrangement" => self.work_arrangement.as_deref(),
            "qualifications" => self.qualifications.as_deref(),
            "severance_interim_date" => self.severance_interim_date.as_deref(),
            _ => None,
        }
    }
}

const LOAD: &str = "SELECT f.name_hanja, f.name_en, f.nationality, f.personal_email, \
     f.photo_upload_id::text AS photo, to_char(f.group_service_start_date, 'YYYY-MM-DD') AS group_start, \
     f.bank_account_registered::text AS bank_account_registered, f.residence_status, \
     to_char(f.residence_end_date, 'YYYY-MM-DD') AS residence_end_date, \
     to_char(f.first_hire_date, 'YYYY-MM-DD') AS first_hire_date, \
     to_char(f.leave_base_date, 'YYYY-MM-DD') AS leave_base_date, f.leave_settlement_basis, \
     f.work_arrangement, f.qualifications::text AS qualifications, \
     to_char(f.severance_interim_date, 'YYYY-MM-DD') AS severance_interim_date, \
     (SELECT jsonb_agg(jsonb_build_object( \
        'name', c.name, 'relation', c.relation, 'phone', c.phone_e164, \
        'contact_notified', c.contact_notified) \
        ORDER BY c.seq)::text \
      FROM employee_emergency_contacts c \
      WHERE c.org_id = f.org_id AND c.employee_id = f.employee_id AND c.voided_at IS NULL) AS contacts \
     FROM employee_personal_facts f WHERE f.org_id = $1 AND f.employee_id = $2";

/// The stored items; all `None` when nothing was recorded yet.
pub async fn load_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee_id: Uuid,
) -> Result<PersonalRow, HrError> {
    let Some(row) = sqlx::query(LOAD)
        .bind(org)
        .bind(employee_id)
        .fetch_optional(tx.as_mut())
        .await?
    else {
        return Ok(PersonalRow::default());
    };
    Ok(PersonalRow {
        name_hanja: row.try_get("name_hanja")?,
        name_en: row.try_get("name_en")?,
        nationality: row.try_get("nationality")?,
        personal_email: row.try_get("personal_email")?,
        emergency_contacts: row.try_get("contacts")?,
        photo: row.try_get("photo")?,
        group_service_start_date: row.try_get("group_start")?,
        bank_account_registered: row.try_get("bank_account_registered")?,
        residence_status: row.try_get("residence_status")?,
        residence_end_date: row.try_get("residence_end_date")?,
        first_hire_date: row.try_get("first_hire_date")?,
        leave_base_date: row.try_get("leave_base_date")?,
        leave_settlement_basis: row.try_get("leave_settlement_basis")?,
        work_arrangement: row.try_get("work_arrangement")?,
        qualifications: row.try_get("qualifications")?,
        severance_interim_date: row.try_get("severance_interim_date")?,
    })
}
