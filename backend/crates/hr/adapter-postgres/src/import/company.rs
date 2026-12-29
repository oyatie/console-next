//! r3:hire-01: the legal entity text (`employees.company`, the display
//! snapshot) of a person an import inserts. It is the name of the legal entity
//! of the workplace the plan places them at, as a registration writes it; with
//! no workplace it is "legal entity undetermined" until someone places them.
//! Never the sheet's name, never a free-text guess.

use std::collections::BTreeMap;

use console_entity_adapter_postgres::draft_name;
use console_entity_adapter_postgres::employment_moves::{entity_label, open_workplace_entity};
use console_hr_domain::import::plan::PlannedRow;
use console_hr_domain::import::setup_org::SetupOrg;
use sqlx::Postgres;
use uuid::Uuid;

use crate::HrError;
use crate::clock::today_kst;
use crate::lifecycle::title_reason::coded;

use console_hr_domain::import::company_review::SOLE_ENTITY_KEY;
/// The text of a person whose legal entity nobody decided (the column is NOT
/// NULL and non-blank; the unplaced queue and the roster show them as "legal
/// entity undetermined").
pub use console_hr_domain::import::plan::ENTITY_UNDECIDED;

pub(super) fn proposals(
    row: &console_hr_domain::import::plan::ImportRow,
    confirmed: &[console_entity_adapter_postgres::name_evidence::CompanyCandidate],
) -> Vec<console_hr_domain::import::names::NameCandidate> {
    confirmed
        .iter()
        .filter_map(|c| {
            let names: Vec<_> = std::iter::once(c.name.as_str())
                .chain(c.alias.as_deref())
                .chain(c.matching_names.iter().map(String::as_str))
                .collect();
            console_hr_domain::import::company_review::candidate_basis(
                row,
                &c.registration_numbers,
                &names,
            )
            .map(|basis| console_hr_domain::import::names::NameCandidate {
                alias: c.alias.clone(),
                id: c.workplace_id,
                name: c.name.clone(),
                basis,
            })
        })
        .collect()
}

/// Workplace id → the name of its legal entity today, for every workplace the
/// plan places a new person at.
///
/// # Errors
/// 422 `workplace_not_open` when a workplace closed after the re-plan; a
/// database fault.
pub async fn entity_names(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    plan: &[PlannedRow],
    setup: &SetupOrg,
) -> Result<BTreeMap<Uuid, String>, HrError> {
    let mut names = BTreeMap::new();
    for workplace in plan
        .iter()
        .filter_map(|row| row.new_person.as_ref()?.workplace_id)
    {
        if names.contains_key(&workplace) {
            continue;
        }
        names.insert(workplace, entity_name(tx, org, workplace, setup).await?);
    }
    Ok(names)
}

/// The name of the legal entity of `workplace` today.
///
/// # Errors
/// As [`entity_names`].
pub async fn entity_name(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    workplace: Uuid,
    setup: &SetupOrg,
) -> Result<String, HrError> {
    let entity = match setup.workplaces.iter().find(|w| w.id == workplace) {
        Some(new) => new.legal_entity_id,
        None => open_workplace_entity(tx.as_mut(), org, workplace, None)
            .await
            .map_err(coded)?,
    };
    // A legal entity setup drafted is named as the file named it, in this apply or an earlier one.
    let label = match setup.legal_entities.iter().find(|e| e.id == entity) {
        Some(new) => Some(new.name.clone()),
        None => match entity_label(tx.as_mut(), org, entity, today_kst()).await {
            Ok(None) => draft_name(tx, org, entity).await?,
            named => named.map_err(coded)?,
        },
    };
    Ok(label
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| ENTITY_UNDECIDED.to_owned()))
}

/// The legal entity text of one planned new person.
#[must_use]
pub fn company_of(workplace: Option<Uuid>, names: &BTreeMap<Uuid, String>) -> String {
    workplace
        .and_then(|w| names.get(&w).cloned())
        .unwrap_or_else(|| ENTITY_UNDECIDED.to_owned())
}

/// The open workplaces of each legal entity, by the key a row names it with and by each of them,
/// and each workplace's entity by name.
type Places = (BTreeMap<String, Vec<Uuid>>, BTreeMap<Uuid, String>);

/// Revalidated on dry run and apply: aliases cannot attach to unconfirmed employers.
pub async fn company_places(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    decisions: &console_hr_domain::import::plan::Decisions,
) -> Result<Places, HrError> {
    let confirmed = console_entity_adapter_postgres::name_evidence::company_candidates(tx, org)
        .await
        .map_err(|e| HrError::internal(e.to_string()))?;
    let mut places = BTreeMap::new();
    for (key, id) in &decisions.company_map {
        let Some(id) = id else {
            continue;
        };
        let candidate = confirmed
            .iter()
            .find(|c| c.workplace_id == *id)
            .ok_or_else(|| {
                coded(
                    console_kernel_core::KernelError::validation(
                        "the company candidate is not certificate-confirmed",
                    )
                    .with_code("entity_certificate_unconfirmed")
                    .with_field("company_map"),
                )
            })?;
        places.insert(key.clone(), candidate.workplaces.clone());
    }
    // A row naming no legal entity is the tenant's one legal entity's, if it has one.
    let sole = console_entity_adapter_postgres::name_evidence::sole_entity_workplaces(tx)
        .await
        .map_err(|e| HrError::internal(e.to_string()))?;
    if let Some(workplaces) = sole {
        places.insert(SOLE_ENTITY_KEY.to_owned(), workplaces);
    }
    let mut names = BTreeMap::new();
    // A row naming no legal entity is read within the one its workplace belongs to.
    for candidate in &confirmed {
        for workplace in &candidate.workplaces {
            names.insert(*workplace, candidate.name.clone());
            places.insert(
                console_hr_domain::import::company_review::workplace_entity_key(*workplace),
                candidate.workplaces.clone(),
            );
        }
    }
    Ok((places, names))
}

#[cfg(test)]
mod tests {
    use super::{ENTITY_UNDECIDED, company_of};
    use std::collections::BTreeMap;
    use uuid::Uuid;

    #[test]
    fn a_placed_person_takes_the_entity_name_and_an_unplaced_one_is_undecided() {
        let w = Uuid::new_v4();
        let names = BTreeMap::from([(w, "주식회사 한빛".to_owned())]);
        assert_eq!(company_of(Some(w), &names), "주식회사 한빛");
        assert_eq!(company_of(None, &names), ENTITY_UNDECIDED);
        assert_eq!(company_of(Some(Uuid::new_v4()), &names), ENTITY_UNDECIDED);
    }
}
