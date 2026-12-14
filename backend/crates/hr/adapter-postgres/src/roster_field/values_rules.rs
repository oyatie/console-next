// SPDX-License-Identifier: LicenseRef-Proprietary
//! Request/response DTOs and value-type validation for per-employee custom roster field values.

use console_hr_domain::text::parse_yyyy_mm_dd;
use console_kernel_core::KernelError;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use super::RosterFieldView;
use super::rules::RosterFieldChoice;
use crate::HrError;
use crate::lifecycle::title_reason::coded;

const VALUE_TEXT_MAX: usize = 2000;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct EmployeeRosterFieldValue {
    pub field_id: Uuid,
    pub label: String,
    pub value_type: String,
    pub section: String,
    pub active: bool,
    pub choices: Vec<RosterFieldChoice>,
    pub value_text: Option<String>,
    pub value_choice_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_choice_label: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    pub updated_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct EmployeeRosterFieldValuesResponse {
    pub employee_id: Uuid,
    pub items: Vec<EmployeeRosterFieldValue>,
    pub can_edit: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PutEmployeeRosterFieldValue {
    pub field_id: Uuid,
    #[serde(default)]
    pub value_text: Option<String>,
    #[serde(default)]
    pub value_choice_id: Option<Uuid>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PutEmployeeRosterFieldsRequest {
    pub values: Vec<PutEmployeeRosterFieldValue>,
}

pub(super) fn invalid_value(code: &'static str, message: &str) -> HrError {
    coded(
        KernelError::validation(message.to_owned())
            .with_code(code)
            .with_field("values"),
    )
}

fn is_valid_decimal(raw: &str) -> bool {
    let body = raw.strip_prefix('-').unwrap_or(raw);
    if body.is_empty() {
        return false;
    }
    match body.split_once('.') {
        Some((int_part, frac_part)) => {
            !int_part.is_empty()
                && !frac_part.is_empty()
                && frac_part.len() <= 6
                && int_part.bytes().all(|b| b.is_ascii_digit())
                && frac_part.bytes().all(|b| b.is_ascii_digit())
        }
        None => body.bytes().all(|b| b.is_ascii_digit()),
    }
}

/// Validates and normalizes one submitted custom field value against its definition.
pub(crate) fn validate_value(
    def: &RosterFieldView,
    input: &PutEmployeeRosterFieldValue,
) -> Result<(Option<String>, Option<Uuid>), HrError> {
    let trimmed_text = input
        .value_text
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if trimmed_text.is_some() && input.value_choice_id.is_some() {
        return Err(invalid_value(
            "roster_field_value_invalid",
            "provide either value_text or value_choice_id, not both",
        ));
    }
    if trimmed_text.is_none() && input.value_choice_id.is_none() {
        return Ok((None, None));
    }
    if !def.active {
        return Err(coded(
            KernelError::conflict("retired roster field cannot accept new values")
                .with_code("roster_field_retired")
                .with_field("values"),
        ));
    }
    match def.value_type.as_str() {
        "CHOICE" => {
            if trimmed_text.is_some() {
                return Err(invalid_value(
                    "roster_field_value_invalid",
                    "CHOICE field requires value_choice_id",
                ));
            }
            let Some(choice_id) = input.value_choice_id else {
                return Ok((None, None));
            };
            if !def.choices.iter().any(|c| c.id == choice_id) {
                return Err(invalid_value(
                    "roster_field_choice_unknown",
                    "value_choice_id does not match any option of this field",
                ));
            }
            Ok((None, Some(choice_id)))
        }
        kind => {
            if input.value_choice_id.is_some() {
                return Err(invalid_value(
                    "roster_field_value_invalid",
                    "non-CHOICE field does not accept value_choice_id",
                ));
            }
            let Some(text) = trimmed_text else {
                return Ok((None, None));
            };
            if text.chars().count() > VALUE_TEXT_MAX
                || text
                    .chars()
                    .any(|c| c.is_control() && c != '\n' && c != '\t')
            {
                return Err(invalid_value(
                    "roster_field_value_invalid",
                    "value_text exceeds length limit or contains control characters",
                ));
            }
            match kind {
                "TEXT" => Ok((Some(text), None)),
                "INTEGER" => {
                    text.parse::<i64>().map_err(|_| {
                        invalid_value(
                            "roster_field_value_invalid",
                            "INTEGER field expects an integer",
                        )
                    })?;
                    Ok((Some(text), None))
                }
                "DECIMAL" => {
                    if !is_valid_decimal(&text) {
                        return Err(invalid_value(
                            "roster_field_value_invalid",
                            "DECIMAL field expects a finite decimal number",
                        ));
                    }
                    Ok((Some(text), None))
                }
                "DATE" => {
                    let parsed = parse_yyyy_mm_dd(&text).map_err(|_| {
                        invalid_value(
                            "roster_field_value_invalid",
                            "DATE field expects YYYY-MM-DD",
                        )
                    })?;
                    Ok((Some(parsed.to_string()), None))
                }
                _ => Err(invalid_value(
                    "roster_field_value_invalid",
                    "unsupported field type",
                )),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn def(kind: &str, active: bool, choices: Vec<RosterFieldChoice>) -> RosterFieldView {
        RosterFieldView {
            id: Uuid::new_v4(),
            label: "Test".into(),
            value_type: kind.into(),
            section: "PERSONAL".into(),
            visibility: "MANAGERS".into(),
            choices,
            active,
        }
    }

    #[test]
    fn validates_each_value_type_and_retire_guard() {
        let choice_id = Uuid::new_v4();
        let choice_def = def(
            "CHOICE",
            true,
            vec![RosterFieldChoice {
                id: choice_id,
                label: "Dorm".into(),
            }],
        );
        let ok = validate_value(
            &choice_def,
            &PutEmployeeRosterFieldValue {
                field_id: choice_def.id,
                value_text: None,
                value_choice_id: Some(choice_id),
            },
        )
        .unwrap();
        assert_eq!(ok, (None, Some(choice_id)));
        assert_eq!(
            validate_value(
                &choice_def,
                &PutEmployeeRosterFieldValue {
                    field_id: choice_def.id,
                    value_text: None,
                    value_choice_id: Some(Uuid::new_v4()),
                },
            )
            .unwrap_err()
            .code,
            "roster_field_choice_unknown"
        );

        let date_def = def("DATE", true, vec![]);
        assert_eq!(
            validate_value(
                &date_def,
                &PutEmployeeRosterFieldValue {
                    field_id: date_def.id,
                    value_text: Some(" 2026-05-01 ".into()),
                    value_choice_id: None,
                },
            )
            .unwrap(),
            (Some("2026-05-01".into()), None)
        );
        assert!(
            validate_value(
                &date_def,
                &PutEmployeeRosterFieldValue {
                    field_id: date_def.id,
                    value_text: Some("bad".into()),
                    value_choice_id: None,
                },
            )
            .is_err()
        );

        let retired = def("TEXT", false, vec![]);
        assert_eq!(
            validate_value(
                &retired,
                &PutEmployeeRosterFieldValue {
                    field_id: retired.id,
                    value_text: Some("new".into()),
                    value_choice_id: None,
                },
            )
            .unwrap_err()
            .code,
            "roster_field_retired"
        );
        // Clearing a retired field is allowed.
        assert_eq!(
            validate_value(
                &retired,
                &PutEmployeeRosterFieldValue {
                    field_id: retired.id,
                    value_text: Some("   ".into()),
                    value_choice_id: None,
                },
            )
            .unwrap(),
            (None, None)
        );
    }
}
