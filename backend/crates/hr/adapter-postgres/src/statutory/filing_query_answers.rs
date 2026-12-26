// SPDX-License-Identifier: LicenseRef-Proprietary
//! What the list says of given filings, for the code that asks for one person or many and not for a page.
use super::{Reader, rows_for};
use crate::HrError;
use crate::authz::HrReach;
use crate::statutory::FilingQuery;
use console_compliance_domain::statutory::{StatutoryRegister, filing::Applicability};
use sqlx::{Postgres, Row, Transaction};
use std::collections::HashMap;
use uuid::Uuid;

/// What the list says of one filing. `acquired`: the acquisition a loss belongs to was reported.
pub(crate) struct Answer {
    pub(crate) applicability: Applicability,
    pub(crate) state: &'static str,
    pub(crate) acquired: bool,
}

/// What the list says of every filing of the sources in `asked` ([`inbox_id`]), whether it applies and its state, for
/// any number of people and no matter who asks. The case of an exit without its event yet is a source too. A filing
/// that the list leaves out has no answer.
pub(crate) async fn answers(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    asked: Vec<String>,
    register: &StatutoryRegister,
) -> Result<HashMap<String, Answer>, HrError> {
    sqlx::query("SET LOCAL jit = off")
        .execute(tx.as_mut())
        .await?;
    let reader = Reader {
        org,
        reach: HrReach::All,
        reported_exits: true,
    };
    let query = FilingQuery::default();
    let rows = rows_for(tx, &reader, &query, register, true, Some(asked), None).await?;
    let mut answers = HashMap::new();
    for row in rows {
        if let Some(filing) = super::super::filing_read::assessment(&row, register)? {
            for id in row.try_get::<Vec<String>, _>("inbox_ids")? {
                let answer = Answer {
                    applicability: filing.applicability.clone(),
                    state: filing.state,
                    acquired: row.try_get("acquisition_filed")?,
                };
                answers.insert(id, answer);
            }
        }
    }
    Ok(answers)
}

pub(crate) fn inbox_id(kind: &str, insurer: &str, source: Uuid) -> String {
    format!("insurance_filing_{kind}_{insurer}:{source}")
}
