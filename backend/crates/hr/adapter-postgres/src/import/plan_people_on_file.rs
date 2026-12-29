// SPDX-License-Identifier: LicenseRef-Proprietary
//! The people a run may name, as the plan compares them.

use std::collections::BTreeMap;

use console_hr_domain::import::cells::parse_import_date;
use console_hr_domain::import::plan::{ImportRow, LeaveOnFile, OnFile};
use sqlx::Postgres;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::HrError;

#[derive(sqlx::FromRow)]
struct PersonRow {
    id: Uuid,
    employee_number: Option<String>,
    name: String,
    name_key: String,
    employment_status: String,
    company: String,
    workplace_id: Option<Uuid>,
    assigned: bool,
    workplace_names: Vec<String>,
    unit_names: Vec<String>,
    birth_date: Option<time::Date>,
    hire_date: Option<String>,
    exit_date: Option<String>,
    org_unit: Option<String>,
    org_unit_id: Option<Uuid>,
    unresolved_org_unit: Option<String>,
    unresolved_workplace: Option<String>,
    job: Option<String>,
    position: Option<String>,
    worksite_name: Option<String>,
    worksite_address: Option<String>,
    updated_at: OffsetDateTime,
    starts: Vec<String>,
    employment_type: Option<String>,
    contract_start_date: Option<String>,
    contract_end_date: Option<String>,
    probation_end_date: Option<String>,
    probation_confirmed: bool,
    leave_start_date: Option<String>,
    leave_type: Option<String>,
    leave_return_date: Option<String>,
    rrn_hmac: Option<Vec<u8>>,
    rrn_hmac_v2: Option<Vec<u8>>,
    aliases: Vec<String>,
    id_type: Option<String>,
    facts: Option<sqlx::types::Json<BTreeMap<String, serde_json::Value>>>,
}

/// The people the rows may be: every holder of an employee number in the file
/// (current or as an alias), every person whose resident registration number
/// hash a row carries, and every namesake (spaces ignored) of a row.
/// Also populates each source row’s identity key for the in-memory plan.
pub async fn people_for_rows(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_uuid: Uuid,
    rows: &mut [ImportRow],
) -> Result<Vec<OnFile>, HrError> {
    // Match the partial unique index under the same database collation. The
    // locale determines both regex whitespace and lowercasing.
    let names: Vec<_> = rows.iter().map(|row| row.name.as_str()).collect();
    let name_keys: Vec<String> = sqlx::query_scalar(
        r"SELECT lower(regexp_replace(name, '\s', '', 'g'))
          FROM unnest($1::text[]) WITH ORDINALITY AS n(name, ordinal) ORDER BY ordinal",
    )
    .bind(&names)
    .fetch_all(tx.as_mut())
    .await?;
    for (row, key) in rows.iter_mut().zip(name_keys) {
        row.name_key = key;
    }
    let numbers: Vec<&str> = rows
        .iter()
        .filter_map(|row| row.employee_number.as_deref())
        .collect();
    let names: Vec<_> = rows.iter().map(|row| row.name_key.as_str()).collect();
    let mut hashes_v2: Vec<&[u8]> = rows.iter().flat_map(ImportRow::v2_hashes).collect();
    hashes_v2.sort_unstable();
    hashes_v2.dedup();
    let mut hashes_v1: Vec<&[u8]> = rows
        .iter()
        .filter_map(|row| row.rrn_hmac.as_deref())
        .collect();
    hashes_v1.sort_unstable();
    hashes_v1.dedup();
    let mut hashes_v1_no_v2: Vec<&[u8]> = rows
        .iter()
        .filter(|row| row.rrn_hmac_v2.is_none() && row.rrn_hmac_v2_candidates.is_empty())
        .filter_map(|row| row.rrn_hmac.as_deref())
        .collect();
    hashes_v1_no_v2.sort_unstable();
    hashes_v1_no_v2.dedup();
    let found: Vec<PersonRow> = sqlx::query_as(concat!(
        "SELECT e.id, e.employee_number, e.name, lower(regexp_replace(e.name, '\\s', '', 'g')) AS name_key, e.employment_status, e.company, e.birth_date, \
                e.hire_date::TEXT AS hire_date, e.exit_date::TEXT AS exit_date, \
                COALESCE((SELECT NULLIF(u.attributes->>'name', '') FROM org_unit_revisions u \
                          WHERE u.org_id = e.org_id AND u.org_unit_id = e.org_unit_id \
                          ORDER BY u.version DESC LIMIT 1), e.org_unit) AS org_unit, e.org_unit_id, \
                e.source_metadata->>'unresolved_org_unit' AS unresolved_org_unit, \
                e.source_metadata->>'unresolved_workplace' AS unresolved_workplace, e.job, \
                e.position, e.worksite_name, e.worksite_address, e.id_type, e.updated_at, \
                ARRAY(SELECT l.effective_date::TEXT FROM employee_lifecycle_events l \
                      WHERE l.org_id = e.org_id AND l.employee_id = e.id \
                        AND l.event_type IN ('ONBOARD', 'REHIRE') \
                        AND l.state IN ('APPLIED', 'SCHEDULED')) AS starts, \
                p.employment_type, p.contract_start_date::TEXT AS contract_start_date, \
                p.contract_end_date::TEXT AS contract_end_date, p.probation_end_date::TEXT AS probation_end_date, \
                p.probation_confirmed_at IS NOT NULL AS probation_confirmed, \
                lv.effective_date::TEXT AS leave_start_date, lv.leave_type, \
                lv.expected_return_date::TEXT AS leave_return_date, \
                r.rrn_hmac, r.rrn_hmac_v2, ea.workplace_id, \
                EXISTS (SELECT 1 FROM employment_assignments a WHERE a.org_id = e.org_id \
                        AND a.employee_id = e.id AND a.superseded_at IS NULL) AS assigned, \
                ARRAY(SELECT DISTINCT w.name FROM workplace_revisions w \
                      WHERE w.org_id = e.org_id AND w.workplace_id = ea.workplace_id) AS workplace_names, \
                ARRAY(SELECT DISTINCT u.attributes->>'name' FROM org_unit_revisions u \
                      WHERE u.org_id = e.org_id AND u.org_unit_id = e.org_unit_id \
                        AND u.attributes->>'name' IS NOT NULL) AS unit_names, \
                ARRAY(SELECT c.from_number FROM employee_number_changes c \
                      WHERE c.org_id = e.org_id AND c.employee_id = e.id \
                        AND c.undone_at IS NULL AND c.from_number IS NOT NULL) AS aliases, \
                (SELECT jsonb_strip_nulls(jsonb_build_object( \
                    'nationality', pf.nationality, 'residence_status', pf.residence_status, \
                    'first_hire_date', pf.first_hire_date, 'leave_base_date', pf.leave_base_date, \
                    'leave_settlement_basis', pf.leave_settlement_basis, \
                    'work_arrangement', pf.work_arrangement, 'qualifications', pf.qualifications, \
                    'severance_interim_date', pf.severance_interim_date)) \
                 FROM (SELECT 1) one LEFT JOIN employee_personal_facts pf \
                   ON pf.org_id = e.org_id AND pf.employee_id = e.id) AS facts \
         FROM person_employees_current e \
         LEFT JOIN employee_employment_profiles p ON p.org_id = e.org_id AND p.employee_id = e.id \
         LEFT JOIN employee_rrn r ON r.org_id = e.org_id AND r.employee_id = e.id \
         LEFT JOIN LATERAL (SELECT l.effective_date, l.leave_type, l.expected_return_date \
             FROM employee_lifecycle_events l \
             WHERE l.org_id = e.org_id AND l.employee_id = e.id \
               AND l.event_type = 'LEAVE_OF_ABSENCE' AND l.state = 'APPLIED' AND NOT",
        crate::event_voided!("l"),
        "    ORDER BY l.effective_date DESC, l.created_at DESC LIMIT 1) lv ON TRUE ",
        crate::assignment_lateral!(),
        "         WHERE e.org_id = $1 AND e.merged_into_employee_id IS NULL \
           AND (e.employee_number = ANY($2) \
                OR lower(regexp_replace(e.name, '\\s', '', 'g')) = ANY($3) \
                OR (r.rrn_hmac_v2 IS NOT NULL AND r.rrn_hmac_v2 = ANY($4)) \
                OR (r.rrn_hmac_v2 IS NULL AND r.rrn_hmac = ANY($5)) \
                OR r.rrn_hmac = ANY($6) \
                OR EXISTS (SELECT 1 FROM employee_number_changes c \
                           WHERE c.org_id = e.org_id AND c.employee_id = e.id \
                             AND c.undone_at IS NULL AND c.from_number = ANY($2))) \
         ORDER BY e.created_at, e.id",
    ))
    .bind(org_uuid)
    .bind(&numbers)
    .bind(&names)
    .bind(&hashes_v2)
    .bind(&hashes_v1)
    .bind(&hashes_v1_no_v2)
    .fetch_all(tx.as_mut())
    .await?;
    found
        .into_iter()
        .map(|p| {
            let mut period_starts: Vec<time::Date> = p
                .starts
                .iter()
                .chain(p.hire_date.iter())
                .filter_map(|day| parse_import_date(day))
                .collect();
            period_starts.sort();
            period_starts.dedup();
            Ok(OnFile {
                id: p.id,
                employee_number: p.employee_number,
                name: p.name,
                name_key: p.name_key,
                status: p.employment_status,
                company: p.company,
                workplace_id: p.workplace_id,
                assigned: p.assigned,
                workplace_names: p.workplace_names,
                unit_names: p.unit_names,
                birth_date: p.birth_date,
                period_starts,
                exit_date: p.exit_date.as_deref().and_then(parse_import_date),
                org_unit: p.org_unit,
                org_unit_id: p.org_unit_id,
                unresolved_org_unit: p.unresolved_org_unit,
                unresolved_workplace: p.unresolved_workplace,
                job: p.job,
                position: p.position,
                worksite_name: p.worksite_name,
                worksite_address: p.worksite_address,
                employment_type: p.employment_type,
                contract_start_date: p.contract_start_date,
                contract_end_date: p.contract_end_date,
                probation_end_date: p.probation_end_date,
                probation_confirmed: p.probation_confirmed,
                leave: p.leave_start_date.map(|start_date| LeaveOnFile {
                    start_date,
                    leave_type: p.leave_type,
                    expected_return_date: p.leave_return_date,
                }),
                observed: p
                    .updated_at
                    .format(&Rfc3339)
                    .map_err(|_| HrError::internal("employee updated_at is not formattable"))?,
                rrn_hmac: p.rrn_hmac,
                rrn_hmac_v2: p.rrn_hmac_v2,
                aliases: p.aliases,
                id_type: p.id_type,
                facts: crate::import::fact_catalogs::stored_facts(p.facts.map(|f| f.0)),
            })
        })
        .collect()
}
