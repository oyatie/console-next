//! BW-19 1: a person already on file (any status, EXITED included) is named
//! instead of silently duplicated.
//!
//! Identity (decisions #6): never a legal ID and never a name alone. A
//! candidate is the same name (spaces ignored) with the same phone or the same
//! date of birth. A registration that names every candidate goes
//! through as the governed exception `DUPLICATE_NAME_CONFIRMED` (low risk).

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Postgres;
use uuid::Uuid;

use crate::HrError;
use crate::directory::types::NormalizedCreateEmployeeRequest;

/// Recorded when the caller says only that this is a different person: the
/// answer is the whole reason.
const DIFFERENT_PERSON: &str = "DIFFERENT_PERSON";

/// The governed override of a `duplicate_candidate` refusal: the caller names
/// every candidate it saw (rule `DUPLICATE_NAME_CONFIRMED`, low risk). A
/// `reason_code` of domain `exception` is taken from clients that still ask.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DuplicateOverride {
    pub candidate_ids: Vec<Uuid>,
    /// Absent adds nothing to the request hash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl DuplicateOverride {
    /// The reason the exception is recorded under.
    pub fn recorded_reason(&self) -> &str {
        self.reason_code
            .as_deref()
            .map_or(DIFFERENT_PERSON, str::trim)
    }
}

/// One person a registration may duplicate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DuplicateCandidate {
    pub employee_id: Uuid,
    pub status: String,
    pub employee_number: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub org_unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hire_date: Option<String>,
    /// `name_phone` or `name_birth_date`: what matched besides the name.
    pub basis: &'static str,
    /// `rehire` for an EXITED person: register them again as the same person
    /// (`POST /api/v1/employees/{id}/rehire`), not as a new one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remedy: Option<&'static str>,
}

/// Every person with the same name (spaces ignored) and the same phone or the
type DuplicateRow = (
    Uuid,
    String,
    Option<String>,
    String,
    Option<String>,
    Option<String>,
    bool,
);

/// same birth date, EXITED included; merged-away rows are not people.
pub async fn duplicate_candidates(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_uuid: Uuid,
    request: &NormalizedCreateEmployeeRequest,
) -> Result<Vec<DuplicateCandidate>, HrError> {
    // Resolve canonical names before looking up contact facts for candidate records.
    let rows: Vec<DuplicateRow> = sqlx::query_as(
        "WITH named AS MATERIALIZED ( \
           SELECT e.id,e.org_id,e.name,e.org_unit,e.org_unit_id,e.hire_on,e.employment_status,e.employee_number,e.birth_date,e.created_at \
           FROM person_employees_current e WHERE e.org_id=$1 AND e.merged_into_employee_id IS NULL \
             AND lower(regexp_replace(e.name, '\\s', '', 'g'))=lower(regexp_replace($2, '\\s', '', 'g')) \
         ) SELECT e.id, e.employment_status, e.employee_number, \
                COALESCE(facts.attributes->>'legal_name', e.name) AS name, \
                COALESCE(NULLIF(unit.attributes->>'name', ''), NULLIF(e.org_unit, '')) AS org_unit, \
                to_char(e.hire_on, 'YYYY-MM-DD') AS hire_date, \
                COALESCE((CASE WHEN facts.attributes ? 'phone' THEN facts.attributes->>'phone' ELSE p.phone_e164 END) = $3, false) AS phone_match \
         FROM named e \
         LEFT JOIN LATERAL (SELECT console_employee_facts(e.org_id,e.id) AS attributes OFFSET 0) facts ON true \
         LEFT JOIN LATERAL (SELECT r.attributes FROM org_unit_revisions r WHERE r.org_id = e.org_id AND r.org_unit_id = e.org_unit_id ORDER BY r.version DESC LIMIT 1) unit ON e.org_unit_id IS NOT NULL \
         LEFT JOIN employee_employment_profiles p \
           ON p.org_id = e.org_id AND p.employee_id = e.id \
         WHERE e.org_id = $1 \
           AND ((CASE WHEN facts.attributes ? 'phone' THEN facts.attributes->>'phone' ELSE p.phone_e164 END) = $3 OR ($4::DATE IS NOT NULL AND e.birth_date = $4::DATE)) \
         ORDER BY e.created_at, e.id",
    )
    .bind(org_uuid)
    .bind(&request.name)
    .bind(&request.phone_e164)
    .bind(request.facts.birth_date.as_deref())
    .fetch_all(tx.as_mut())
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(employee_id, status, employee_number, name, org_unit, hire_date, phone_match)| {
                let remedy = (status == "EXITED").then_some("rehire");
                DuplicateCandidate {
                    employee_id,
                    status,
                    employee_number,
                    name: Some(name),
                    org_unit,
                    hire_date,
                    basis: if phone_match {
                        "name_phone"
                    } else {
                        "name_birth_date"
                    },
                    remedy,
                }
            },
        )
        .collect())
}

/// Refuses with 409 `duplicate_candidate` unless an override names every
/// candidate. Returns the override the registration was admitted under.
///
/// # Errors
/// 409 `duplicate_candidate` listing the candidates; 422 for an override with
/// a blank reason, a note without its reason or a person who is not a candidate.
pub fn admit_duplicates<'a>(
    candidates: &[DuplicateCandidate],
    duplicate_override: Option<&'a DuplicateOverride>,
) -> Result<Option<&'a DuplicateOverride>, HrError> {
    if let Some(given) = duplicate_override {
        let reasoned = match given.reason_code.as_deref() {
            Some(code) => !code.trim().is_empty() && code.len() <= 64,
            None => given.note.is_none(),
        };
        if !reasoned {
            return Err(HrError::validation(
                "duplicate_override.reason_code must be 1 to 64 characters, and a note needs one",
            ));
        }
        if given
            .candidate_ids
            .iter()
            .any(|id| !candidates.iter().any(|c| c.employee_id == *id))
        {
            return Err(HrError::validation(
                "duplicate_override.candidate_ids names someone who is not a candidate",
            ));
        }
    }
    if candidates.is_empty() {
        return Ok(None);
    }
    let covered = duplicate_override.is_some_and(|given| {
        candidates
            .iter()
            .all(|c| given.candidate_ids.contains(&c.employee_id))
    });
    if !covered {
        return Err(HrError {
            errors: None,
            status: http::StatusCode::CONFLICT,
            code: "duplicate_candidate",
            message: format!(
                "{} people on file may be this person; register again as one of them, or confirm a different person",
                candidates.len()
            ),
            refusals: Some(Box::new(json!(candidates))),
        });
    }
    Ok(duplicate_override)
}

/// The exception payload: ids and codes only (no name, phone or note text).
pub fn override_payload(employee_id: Uuid, given: &DuplicateOverride) -> Value {
    let mut candidate_ids = given.candidate_ids.clone();
    candidate_ids.sort();
    json!({
        "employee_id": employee_id,
        "candidate_ids": candidate_ids,
        "reason_code": given.recorded_reason(),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn candidate(status: &str) -> DuplicateCandidate {
        DuplicateCandidate {
            employee_id: Uuid::new_v4(),
            status: status.to_owned(),
            employee_number: None,
            name: None,
            org_unit: None,
            hire_date: None,
            basis: "name_phone",
            remedy: (status == "EXITED").then_some("rehire"),
        }
    }

    fn cover(ids: Vec<Uuid>) -> DuplicateOverride {
        DuplicateOverride {
            candidate_ids: ids,
            reason_code: Some("OTHER".to_owned()),
            note: Some("동명이인".to_owned()),
        }
    }

    #[test]
    fn no_candidate_admits_without_an_override() {
        assert_eq!(admit_duplicates(&[], None).unwrap(), None);
    }

    #[test]
    fn a_candidate_refuses_until_every_one_is_named() {
        let both = [candidate("ACTIVE"), candidate("EXITED")];
        let refused = admit_duplicates(&both, None).unwrap_err();
        assert_eq!(
            (refused.status.as_u16(), refused.code),
            (409, "duplicate_candidate")
        );
        let listed = refused.refusals.unwrap();
        assert_eq!(listed[1]["remedy"], "rehire");
        assert!(listed[0].get("remedy").is_none());
        let partial = cover(vec![both[0].employee_id]);
        assert_eq!(
            admit_duplicates(&both, Some(&partial)).unwrap_err().code,
            "duplicate_candidate"
        );
        let full = cover(vec![both[0].employee_id, both[1].employee_id]);
        assert_eq!(admit_duplicates(&both, Some(&full)).unwrap(), Some(&full));
    }

    #[test]
    fn an_override_takes_no_blank_reason_no_loose_note_and_only_real_candidates() {
        let one = [candidate("ACTIVE")];
        let mut blank = cover(vec![one[0].employee_id]);
        blank.reason_code = Some(" ".to_owned());
        let mut loose = blank.clone();
        loose.reason_code = None;
        for given in [blank, loose] {
            assert_eq!(
                admit_duplicates(&one, Some(&given)).unwrap_err().code,
                "validation"
            );
        }
        let stranger = cover(vec![Uuid::new_v4()]);
        assert_eq!(
            admit_duplicates(&one, Some(&stranger)).unwrap_err().code,
            "validation"
        );
        assert_eq!(
            admit_duplicates(&[], Some(&stranger)).unwrap_err().code,
            "validation"
        );
    }

    #[test]
    fn the_payload_carries_no_free_text() {
        let id = Uuid::new_v4();
        let payload = override_payload(id, &cover(vec![id]));
        assert!(payload.get("note").is_none());
        assert_eq!(payload["reason_code"], "OTHER");
    }

    #[test]
    fn a_different_person_needs_no_reason() {
        let one = [candidate("ACTIVE")];
        let id = one[0].employee_id;
        let bare: DuplicateOverride =
            serde_json::from_value(json!({ "candidate_ids": [id] })).unwrap();
        assert_eq!(admit_duplicates(&one, Some(&bare)).unwrap(), Some(&bare));
        assert_eq!(override_payload(id, &bare)["reason_code"], DIFFERENT_PERSON);
        assert_eq!(json!(bare), json!({ "candidate_ids": [id] }));
    }
}
