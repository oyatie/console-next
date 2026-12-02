//! The rehire request (BW-19 2) and its normalisation.

use console_hr_domain::profile::enums::{EmploymentType, PayUnit};
use console_hr_domain::text::{
    normalize_enum_text, normalize_optional_limited_text, normalize_optional_text, parse_yyyy_mm_dd,
};
use serde::Deserialize;
use uuid::Uuid;

use crate::HrError;
use crate::digest::sha256_hex;
use crate::directory::normalize::required_employee_text;
use crate::idempotency::normalize_idempotency_key;

/// `POST /api/v1/employees/{id}/rehire`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RehireEmployeeRequest {
    /// The new period's first day (`YYYY-MM-DD`, after the last exit date).
    pub hire_date: String,
    #[serde(deserialize_with = "deserialize_enum_10")]
    pub employment_type: String,
    pub org_unit_id: Uuid,
    pub position: String,
    /// Defaults to the legal entity of the last period.
    #[serde(default)]
    pub company: Option<String>,
    /// Required for CONTRACT, refused otherwise.
    #[serde(default)]
    pub contract_end_date: Option<String>,
    /// Required contact when an imported former employee has no profile.
    #[serde(default)]
    pub phone: Option<String>,
    /// Required base pay when the person has no profile yet.
    #[serde(default)]
    pub base_pay_won: Option<i64>,
    #[serde(default)]
    pub pay_unit: Option<String>,
    #[serde(default)]
    pub acknowledge_open_exit_case: bool,
    pub idempotency_key: String,
}

impl RehireEmployeeRequest {
    /// The idempotency hash: this person and every normalised field.
    pub fn request_hash(&self, employee_id: Uuid) -> String {
        let payload = format!(
            "rehire:{employee_id}:{}:{}:{}:{}:{:?}:{:?}:{:?}:{:?}",
            self.hire_date,
            self.employment_type,
            self.org_unit_id,
            self.position,
            self.company,
            self.contract_end_date,
            self.phone,
            self.base_pay_won,
        );
        let payload = match &self.pay_unit {
            Some(unit) => format!("{payload}:pay_unit:{unit}"),
            None => payload,
        };
        let payload = if self.acknowledge_open_exit_case {
            format!("{payload}:acknowledge_open_exit_case:true")
        } else {
            payload
        };
        sha256_hex(payload.as_bytes())
    }
}

/// Trims and checks the request: a known employment type, a date, and a
/// contract end exactly when the type is CONTRACT (on or after the first day).
///
/// # Errors
/// 422 `validation`.
pub fn normalize_rehire(
    mut request: RehireEmployeeRequest,
) -> Result<RehireEmployeeRequest, HrError> {
    request.employment_type = normalize_enum_text(request.employment_type);
    EmploymentType::parse(&request.employment_type)?;
    let hire = parse_yyyy_mm_dd(request.hire_date.trim())?;
    request.hire_date = hire.to_string();
    request.position = required_employee_text(request.position, "position")?;
    request.company = normalize_optional_limited_text(request.company, 200, "company")?;
    request.idempotency_key = normalize_idempotency_key(request.idempotency_key)?;
    let end = normalize_optional_text(request.contract_end_date.take())
        .map(|raw| parse_yyyy_mm_dd(&raw))
        .transpose()?;
    match (request.employment_type.as_str(), end) {
        ("CONTRACT", None) => {
            return Err(HrError::validation(
                "contract_end_date is required for CONTRACT employment",
            ));
        }
        ("CONTRACT", Some(end)) if end < hire => {
            return Err(HrError::validation(
                "contract_end_date must be on or after hire_date",
            ));
        }
        ("CONTRACT", Some(_)) => {}
        (_, Some(_)) => {
            return Err(HrError::validation(
                "contract_end_date is only for CONTRACT employment",
            ));
        }
        (_, None) => {}
    }
    request.contract_end_date = end.map(|date| date.to_string());
    request.pay_unit = normalize_optional_text(request.pay_unit)
        .map(|unit| PayUnit::parse(&normalize_enum_text(unit)).map(|unit| unit.as_str().to_owned()))
        .transpose()?;
    Ok(request)
}

pub(super) fn validate_period(exit: Option<&str>, hire: &str) -> Result<(), HrError> {
    let hire_date = parse_yyyy_mm_dd(hire)?;
    let exit_date = exit.map(parse_yyyy_mm_dd).transpose()?;
    console_hr_domain::lifecycle::rehire::check_rehire_date(hire_date, exit_date).map_err(|error| {
        HrError {
            errors: None,
            status: http::StatusCode::UNPROCESSABLE_ENTITY,
            code: error.code.unwrap_or("validation"),
            message: error.message,
            refusals: Some(Box::new(
                serde_json::json!([{ "field": "hire_date", "exit_date": exit, "hire_date": hire }]),
            )),
        }
    })
}

fn deserialize_enum_10<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    console_kernel_core::validation::deserialize_enum_string(
        deserializer,
        &[
            "REGULAR",
            "CONTRACT",
            "PART_TIME",
            "INTERN",
            "DAILY",
            "EXECUTIVE",
            "DISPATCHED_IN",
            "OUTSOURCED_ON_SITE",
            "FREELANCE",
        ],
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn rehire(unit: Uuid) -> RehireEmployeeRequest {
        RehireEmployeeRequest {
            hire_date: "2027-01-02".into(),
            employment_type: "REGULAR".into(),
            org_unit_id: unit,
            position: "Staff".into(),
            company: None,
            contract_end_date: None,
            phone: None,
            base_pay_won: None,
            pay_unit: None,
            acknowledge_open_exit_case: false,
            idempotency_key: "rehire-replay".into(),
        }
    }

    #[test]
    fn company_is_kept_at_200_characters_after_trimming_and_refused_past_them() {
        let with = |company: String| RehireEmployeeRequest {
            company: Some(company),
            ..rehire(Uuid::new_v4())
        };
        let limit = "é".repeat(200);
        let kept = normalize_rehire(with(format!(" {limit} "))).unwrap();
        assert_eq!(kept.company.as_ref(), Some(&limit));
        let error = normalize_rehire(with(format!("{limit}é"))).unwrap_err();
        assert_eq!(error.status, http::StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(error.code, "validation");
        assert_eq!(error.message, "company must be 200 characters or fewer");
        assert_eq!(error.errors.unwrap()[0].field, "company");
    }

    #[test]
    fn omitted_pay_unit_keeps_the_released_rehire_idempotency_hash() {
        let employee = Uuid::new_v4();
        let unit = Uuid::new_v4();
        let request = rehire(unit);
        let released = sha256_hex(
            format!("rehire:{employee}:2027-01-02:REGULAR:{unit}:Staff:None:None:None:None")
                .as_bytes(),
        );
        assert_eq!(request.request_hash(employee), released);
        let with_unit = RehireEmployeeRequest {
            pay_unit: Some("HOURLY".into()),
            ..request
        };
        assert_ne!(with_unit.request_hash(employee), released);
    }
}
