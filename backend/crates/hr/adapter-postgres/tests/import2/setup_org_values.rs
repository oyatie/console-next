// SPDX-License-Identifier: LicenseRef-Proprietary
//! A setup roster with a short company column beside the registered name, and a row whose
//! company cell holds the representatives a merged cell spilled: one legal entity is created,
//! under its registered name; the spilled names are asked about, held open without stopping
//! the apply, and a guessed answer to that question is still refused. People and companies
//! are synthetic.

use std::collections::BTreeMap;

use console_hr_domain::import::plan::Decisions;
use sqlx::PgPool;
use uuid::Uuid;

use crate::harness::synthetic_identity::synthetic_rrn;
use crate::harness::{confirmed, importer, table};
use crate::setup_org::{ENTITIES, PLACED, count, dry, placed};

const SHORT: &str = "GANATECH";
const FORMAL: &str = "Ganatech Co., Ltd.";
const SPILL: &str = "Kim Example, Park Example";

fn two_company_columns() -> Vec<Vec<String>> {
    let header = [
        "company",
        "entity",
        "name",
        "rrn",
        "employee_number",
        "hire_date",
    ];
    let mut rows = vec![header.map(str::to_owned).to_vec()];
    for (n, (company, entity)) in [(SHORT, FORMAL), (SPILL, "")].iter().enumerate() {
        let number = format!("CN-{n}");
        rows.push(vec![
            (*company).into(),
            (*entity).into(),
            format!("Synthetic Staff {n}"),
            synthetic_rrn(&number),
            number,
            "2026-01-01".into(),
        ]);
    }
    rows
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_registered_name_is_the_one_legal_entity_and_spilled_names_are_asked(pool: PgPool) {
    let i = importer(pool).await;
    let (run, plan) = dry(&i, "two-company-columns.xlsx", &two_company_columns()).await;
    let creates = plan.setup_creates.as_ref().unwrap();
    assert_eq!(creates.legal_entities, 1);
    let at = placed(&plan);
    assert!(at[0].0.is_some() && at[1].0.is_none(), "{at:?}");
    let asked: Vec<_> = (plan.review.items.iter())
        .filter(|item| item.value.as_deref() == Some(SPILL))
        .collect();
    assert_eq!(asked.len(), 1, "{:?}", plan.review.items);
    assert!(!asked[0].blocking);
    // A guessed answer to the spilled names is refused, as after go-live.
    let mut forged = Decisions::default();
    let key = asked[0].resolution.as_ref().unwrap().key.clone();
    forged.company_map.insert(key, Some(Uuid::new_v4()));
    let refused = i.try_dry_run(run, forged).await.unwrap_err();
    assert_eq!(refused.code, "entity_certificate_unconfirmed");
    let plan = i.dry_run(run, Decisions::default()).await;
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    let names: Vec<String> = sqlx::query_scalar(
        "SELECT r.name FROM legal_entities e JOIN legal_entity_revisions r ON r.legal_entity_id = e.id \
         WHERE e.org_id = $1 AND e.voided_at IS NULL",
    )
    .bind(i.org())
    .fetch_all(&i.owner)
    .await
    .unwrap();
    assert_eq!(names, [FORMAL]);
    assert_eq!(count(&i, ENTITIES).await, 1);
    assert_eq!(
        count(&i, "SELECT count(*) FROM employees WHERE org_id = $1").await,
        2
    );
    assert_eq!(count(&i, PLACED).await, 1);
}

/// The same file with a third company column, the columns confirmed as detected: the person's
/// confirmation leaves the other company columns unmapped, and the registered name still names
/// the one legal entity.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_registered_name_wins_once_the_columns_are_confirmed_as_detected(pool: PgPool) {
    let i = importer(pool).await;
    let mut rows = two_company_columns();
    rows[0].insert(2, "corporation".into());
    rows[1].insert(2, FORMAL.into());
    rows[2].insert(2, String::new());
    let cells: Vec<Vec<&str>> = (rows.iter())
        .map(|r| r.iter().map(String::as_str).collect())
        .collect();
    let sheet: Vec<&[&str]> = cells.iter().map(Vec::as_slice).collect();
    let sheets = [table("People", 0, &sheet)];
    let mapping = confirmed(&sheets, &BTreeMap::new());
    let run = i
        .preview("three.xlsx", &sheets, &mapping)
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, Decisions::default()).await;
    assert_eq!(plan.setup_creates.as_ref().unwrap().legal_entities, 1);
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    let names: Vec<String> = sqlx::query_scalar(
        "SELECT r.name FROM legal_entities e JOIN legal_entity_revisions r ON r.legal_entity_id = e.id \
         WHERE e.org_id = $1 AND e.voided_at IS NULL",
    )
    .bind(i.org())
    .fetch_all(&i.owner)
    .await
    .unwrap();
    assert_eq!(names, [FORMAL]);
}
