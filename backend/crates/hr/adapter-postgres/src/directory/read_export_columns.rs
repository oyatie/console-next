// SPDX-License-Identifier: LicenseRef-Proprietary
//! `GET /employees/export.csv?columns=`: the columns the reader chose, in that order. The header
//! row holds their keys, states are codes and dates ISO, so the client writes both in its own words.

use std::collections::{BTreeMap, BTreeSet};

use console_hr_domain::profile::mask::RevealField;
use console_kernel_core::kr::PhoneE164;
use console_platform_authz::cedar_pbac::visible::EmployeeVisibility;
use console_platform_authz::{Feature, Principal};
use sqlx::postgres::PgRow;
use sqlx::{Postgres, QueryBuilder, Row, Transaction};
use time::Date;
use uuid::Uuid;

use crate::HrError;
use crate::authz::{HrReach, Tier, hr_reach_in};
use crate::directory::read_export::csv_field;
use crate::directory::read_visibility::{push_within, visibility};

/// One column's SQL today and, where it differs, on an `as_of` day (`$day`).
struct Column {
    key: &'static str,
    today: &'static str,
    on_day: Option<&'static str>,
    /// Shown to those who edit the person; masked for everybody else.
    personal: bool,
}

const fn column(key: &'static str, today: &'static str) -> Column {
    Column {
        key,
        today,
        on_day: None,
        personal: false,
    }
}
const fn dated(key: &'static str, today: &'static str, on_day: &'static str) -> Column {
    Column {
        key,
        today,
        on_day: Some(on_day),
        personal: false,
    }
}
const fn personal(key: &'static str, today: &'static str) -> Column {
    Column {
        key,
        today,
        on_day: None,
        personal: true,
    }
}

const ORG_UNIT: &str = "org_unit";
static COLUMNS: [Column; 19] = [
    column("name", "e.name"),
    column("employee_number", "e.employee_number"),
    dated(
        "company",
        crate::export_name_sql!(company, "entity_today()"),
        crate::export_name_sql!(company, "$day"),
    ),
    dated(
        "workplace",
        crate::export_name_sql!(workplace, "entity_today()"),
        crate::export_name_sql!(workplace, "$day"),
    ),
    dated(ORG_UNIT, "e.org_unit", "ao.org_unit"),
    dated(
        "position",
        "COALESCE((SELECT NULLIF(btrim(t.label), '') FROM job_titles t WHERE t.org_id = e.org_id AND t.id = e.job_title_id), NULLIF(btrim(e.position), ''))",
        "NULLIF(btrim(ao.position), '')",
    ),
    dated(
        "position_kind",
        "(SELECT t.label FROM job_titles t WHERE t.org_id = e.org_id AND t.id = e.position_kind_id)",
        "NULL::text",
    ),
    dated(
        "grade",
        "(SELECT t.label FROM job_titles t WHERE t.org_id = e.org_id AND t.id = e.grade_id)",
        "NULL::text",
    ),
    column("employment_type", "p.employment_type"),
    dated("hire_date", "e.hire_on::text", "ao.hire_on::text"),
    dated(
        "employment_status",
        "entity_employment_status_on(entity_today(), e.hire_on, e.exit_on, e.employment_status)",
        "ao.status",
    ),
    dated(
        "exit_date",
        "e.exit_on::text",
        "CASE WHEN ao.exit_on <= $day THEN ao.exit_on::text END",
    ),
    column("job", "e.job"),
    column("contract_end_date", "p.contract_end_date::text"),
    column("leave_remaining", "e.leave_remaining::text"),
    personal("birth_date", "e.birth_date::text"),
    personal(
        "sex",
        "(SELECT f.sex FROM employee_register_facts f WHERE f.org_id = e.org_id AND f.employee_id = e.id)",
    ),
    personal(
        "phone",
        "CASE WHEN console_employee_facts(e.org_id,e.id) ? 'phone' THEN console_employee_facts(e.org_id,e.id)->>'phone' ELSE p.phone_e164 END",
    ),
    personal(
        "address",
        "(SELECT a.road_addr_part1 || COALESCE(', ' || a.detail, '') || COALESCE(' ' || a.road_addr_part2, '') FROM employee_register_facts f JOIN employee_addresses a ON a.org_id = f.org_id AND a.id = f.address_id WHERE f.org_id = e.org_id AND f.employee_id = e.id)",
    ),
];

/// A field the company added to its personnel card, by its id.
const OWN_FIELD: &str = "rf:";
const OWN_FIELD_SQL: &str = "(SELECT COALESCE(v.value_text, (SELECT c->>'label' FROM jsonb_array_elements(d.choices) c WHERE c->>'id' = v.value_choice_id::text)) \
     FROM roster_field_values v JOIN roster_field_definitions d ON d.org_id = v.org_id AND d.id = v.field_id \
     WHERE v.org_id = e.org_id AND v.employee_id = e.id AND v.field_id = ";

enum Chosen {
    Known(&'static Column),
    Own(Uuid),
}

/// The chosen columns with what writing them needs.
pub(crate) struct ExportColumns {
    chosen: Vec<Chosen>,
    /// Where the reader edits people; present when a personal column is chosen.
    edit: Option<(HrReach, Option<EmployeeVisibility>)>,
    /// Each department's path below its workplace, outermost first.
    paths: BTreeMap<Uuid, String>,
}

impl ExportColumns {
    /// The columns of `raw`, or none when it names none. A personal column takes
    /// `employee_directory_manage`.
    pub(crate) fn parse(raw: Option<&str>, principal: &Principal) -> Result<Option<Self>, HrError> {
        let Some(raw) = raw.map(str::trim).filter(|raw| !raw.is_empty()) else {
            return Ok(None);
        };
        let mut seen = BTreeSet::new();
        let chosen = raw
            .split(',')
            .map(|key| {
                let known = (COLUMNS.iter().find(|c| c.key == key)).map(Chosen::Known);
                let own = || Uuid::parse_str(key.strip_prefix(OWN_FIELD)?).ok();
                (known.or_else(|| own().map(Chosen::Own)))
                    .filter(|_| seen.insert(key))
                    .ok_or_else(|| {
                        HrError::validation(
                            "columns must be a comma-separated list of columns, each once",
                        )
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let edit = (chosen.iter())
            .any(|c| matches!(c, Chosen::Known(c) if c.personal))
            .then(|| hr_reach_in(principal, Feature::EmployeeDirectoryManage, Tier::Branch))
            .transpose()?
            .map(|reach| (reach, None));
        Ok(Some(Self {
            chosen,
            edit,
            paths: BTreeMap::new(),
        }))
    }

    pub(crate) fn keys(&self) -> Vec<String> {
        (self.chosen.iter())
            .map(|c| match c {
                Chosen::Known(c) => c.key.to_owned(),
                Chosen::Own(id) => format!("{OWN_FIELD}{id}"),
            })
            .collect()
    }

    pub(crate) fn personal(&self) -> bool {
        self.edit.is_some()
    }

    pub(crate) async fn load(
        &mut self,
        tx: &mut Transaction<'_, Postgres>,
        principal: &Principal,
    ) -> Result<(), HrError> {
        if let Some((_, edit)) = &mut self.edit {
            *edit = visibility(tx, principal, Feature::EmployeeDirectoryManage).await?;
        }
        if (self.chosen.iter()).any(|c| matches!(c, Chosen::Known(c) if c.key == ORG_UNIT)) {
            let reads = visibility(tx, principal, Feature::EmployeeDirectoryRead).await?;
            self.paths = unit_paths(tx, reads.as_ref()).await?;
        }
        Ok(())
    }

    /// `SELECT` the columns by position, then the department's id and whether the reader edits
    /// the person.
    pub(crate) fn push_select(&self, builder: &mut QueryBuilder<Postgres>, as_of: Option<Date>) {
        builder.push("SELECT ");
        for chosen in &self.chosen {
            match (chosen, as_of) {
                (Chosen::Own(id), _) => {
                    builder.push(OWN_FIELD_SQL).push_bind(*id).push(")");
                }
                (Chosen::Known(c), Some(day)) => {
                    for (index, part) in c.on_day.unwrap_or(c.today).split("$day").enumerate() {
                        if index > 0 {
                            builder.push_bind(day).push("::date");
                        }
                        builder.push(part);
                    }
                }
                (Chosen::Known(c), None) => {
                    builder.push(c.today);
                }
            }
            builder.push(", ");
        }
        builder.push(match as_of {
            Some(_) => "ao.org_unit_id::text",
            None => "e.org_unit_id::text",
        });
        builder.push(" AS unit_id, (TRUE");
        if let Some((reach, edit)) = &self.edit {
            builder.push(" AND ");
            push_within(builder, reach, edit);
        }
        builder.push(") AS edits");
    }

    pub(crate) fn push_row(&self, csv: &mut String, row: &PgRow) -> Result<(), HrError> {
        let edits: bool = row.try_get::<Option<bool>, _>("edits")? == Some(true);
        for (index, chosen) in self.chosen.iter().enumerate() {
            if index > 0 {
                csv.push(',');
            }
            let value = row.try_get::<Option<String>, _>(index)?.unwrap_or_default();
            let value = match chosen {
                Chosen::Known(c) if c.key == ORG_UNIT => {
                    let id: Option<String> = row.try_get("unit_id")?;
                    // An older placement holds the department's id where its name belongs.
                    let id = Uuid::parse_str(id.as_deref().unwrap_or(&value)).ok();
                    (id.and_then(|id| self.paths.get(&id)).cloned()).unwrap_or(value)
                }
                Chosen::Known(c) if c.personal && !edits => {
                    RevealField::from_column(c.key).map_or_else(String::new, |f| f.masked(&value))
                }
                Chosen::Known(c) if c.key == "phone" => {
                    PhoneE164::parse(&value).map_or(value, |phone| phone.display())
                }
                _ => value,
            };
            csv.push_str(&csv_field(&value));
        }
        csv.push_str("\r\n");
        Ok(())
    }
}

/// How far up a department's parents are read: deeper than any org tree the console draws.
const DEPTH: usize = 32;

/// Every department's path as the import reads one back, from the first department the reader
/// sees; empty for a workplace's own unit.
async fn unit_paths(
    tx: &mut Transaction<'_, Postgres>,
    reads: Option<&EmployeeVisibility>,
) -> Result<BTreeMap<Uuid, String>, HrError> {
    let units: Vec<(Uuid, String, Option<Uuid>, bool)> = sqlx::query_as(
        "SELECT u.id, latest.attributes->>'name', NULLIF(latest.attributes->>'parent_id', '')::uuid, \
                latest.attributes->>'kind' IN ('department', 'team') FROM org_units u \
         JOIN LATERAL (SELECT attributes FROM org_unit_revisions r \
             WHERE r.org_id = u.org_id AND r.org_unit_id = u.id ORDER BY r.version DESC LIMIT 1) latest ON true \
         WHERE latest.attributes->>'name' IS NOT NULL AND latest.attributes->>'kind' IS NOT NULL",
    )
    .fetch_all(tx.as_mut())
    .await?;
    let by_id: BTreeMap<Uuid, _> = (units.iter())
        .map(|(id, name, parent, inner)| (*id, (name.as_str(), *parent, *inner)))
        .collect();
    let path = |id: &Uuid| {
        let mut chain = Vec::new();
        let mut at = Some(*id);
        while let Some((name, parent, true)) = at.and_then(|id| by_id.get(&id)).copied() {
            if chain.len() == DEPTH {
                break;
            }
            chain.insert(0, name);
            at = parent.filter(|id| reads.is_none_or(|r| r.permits_department(*id)));
        }
        chain.join(" > ")
    };
    Ok(by_id.keys().map(|id| (*id, path(id))).collect())
}
