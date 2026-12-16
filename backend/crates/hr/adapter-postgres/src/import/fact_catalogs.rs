// SPDX-License-Identifier: LicenseRef-Proprietary
//! The reference catalogs a run's roster fact cells are read against.

use console_hr_domain::import::facts::{FactCatalogs, country_keys};
use sqlx::Postgres;

use crate::HrError;

/// The reference catalogs roster fact cells are read against: the countries and
/// the residence statuses in force today.
pub async fn fact_catalogs(
    tx: &mut sqlx::Transaction<'_, Postgres>,
) -> Result<FactCatalogs, HrError> {
    let countries: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT code, label_ko, label_en, search_terms FROM country_code_versions \
         WHERE valid_from <= CURRENT_DATE AND (valid_to IS NULL OR CURRENT_DATE < valid_to)",
    )
    .fetch_all(tx.as_mut())
    .await?;
    let residence: Vec<String> = sqlx::query_scalar(
        "SELECT code FROM residence_status_versions \
         WHERE valid_from <= CURRENT_DATE AND (valid_to IS NULL OR CURRENT_DATE < valid_to)",
    )
    .fetch_all(tx.as_mut())
    .await?;
    Ok(FactCatalogs {
        countries: (countries.iter())
            .flat_map(|(code, ko, en, terms)| country_keys(code, ko, en, terms))
            .collect(),
        residence: residence.into_iter().collect(),
    })
}
