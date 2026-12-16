// SPDX-License-Identifier: LicenseRef-Proprietary
//! The legal entity an operator picks for a company cell is remembered like any other value
//! answer: the next file naming the company the same way is answered the same. A remembered
//! answer whose legal entity is no longer certificate-confirmed (a draft added by name during
//! setup) is dropped, never sent to the certificate check that would refuse the dry run.

use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_hr_domain::import::plan::Decisions;
use sqlx::PgPool;
use uuid::Uuid;

use crate::file_place::{SITE, roster, set_up};
use crate::harness::{confirmed, importer, table};

const LABEL: &str = "Synthetic Unrelated Holdings";

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_picked_legal_entity_answers_the_next_file_naming_it_the_same(pool: PgPool) {
    let i = importer(pool).await;
    let (site, _) = set_up(&i, SITE).await;
    // After go-live: during setup an entity the console lacks is created, not asked about.
    i.operating().await;
    let file = || [roster(LABEL, SITE)];
    let first = i
        .preview("first.xlsx", &file(), &WorkbookMappingRequest::default())
        .await
        .unwrap()
        .run_id;
    let asked = i.dry_run(first, Decisions::default()).await;
    let key = asked
        .review
        .items
        .iter()
        .find(|item| item.reason == "file_company_unknown")
        .and_then(|item| item.resolution.as_ref())
        .unwrap_or_else(|| panic!("{:?}", asked.review.items))
        .key
        .clone();
    let mut decisions = Decisions::default();
    decisions.company_map.insert(key.clone(), Some(site));
    let placed = i.dry_run(first, decisions).await;
    i.apply(first, &placed.dry_run_digest).await.unwrap();

    let again = i
        .preview("again.xlsx", &file(), &WorkbookMappingRequest::default())
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(again, Decisions::default()).await;
    assert!(
        plan.review
            .items
            .iter()
            .all(|item| item.reason != "file_company_unknown"),
        "{:?}",
        plan.review.items
    );
    assert!(
        plan.remembered
            .iter()
            .any(|r| r.decision == "company_map" && r.key == key),
        "{:?}",
        plan.remembered
    );
    assert_eq!(plan.decisions.company_map.get(&key), Some(&Some(site)));
}

/// A formal legal entity name: during setup the import creates it as a draft, with no certificate.
const FORMAL: &str = "주식회사 가나테크";

fn named_file() -> Vec<console_hr_domain::import::grid::GridSheet> {
    vec![table(
        "인사 명부",
        0,
        &[
            &["법인", "성명", "사번", "입사일", "고용형태"],
            &[FORMAL, "김직원", "1001", "2026-01-01", "정규직"],
        ],
    )]
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_remembered_answer_to_a_draft_legal_entity_is_dropped_not_refused(pool: PgPool) {
    let i = importer(pool).await;
    let sheets = named_file();
    let mapping = confirmed(&sheets, &std::collections::BTreeMap::new());
    let first = i.preview("first.xlsx", &sheets, &mapping).await.unwrap();
    let dry = i.dry_run(first.run_id, Decisions::default()).await;
    assert_eq!(dry.setup_creates.as_ref().unwrap().legal_entities, 1);
    i.apply(first.run_id, &dry.dry_run_digest).await.unwrap();
    let draft: Uuid = sqlx::query_scalar("SELECT id FROM workplaces WHERE org_id = $1")
        .bind(i.org())
        .fetch_one(&i.owner)
        .await
        .unwrap();
    // As if an earlier file's answer had pointed the company at the draft.
    let key = format!("{}:{FORMAL}:", FORMAL.len());
    sqlx::query(
        "INSERT INTO import_value_memory (org_id, field, source_value, mapped, updated_by) \
         VALUES ($1, 'company', $2, $3, $4)",
    )
    .bind(i.org())
    .bind(&key)
    .bind(draft.to_string())
    .bind(*i.f.principal.user_id.as_uuid())
    .execute(&i.owner)
    .await
    .unwrap();

    let again = i.preview("again.xlsx", &sheets, &mapping).await.unwrap();
    let plan = i
        .try_dry_run(again.run_id, Decisions::default())
        .await
        .unwrap_or_else(|e| panic!("{} {}", e.code, e.message));
    assert!(
        plan.remembered.iter().all(|r| r.decision != "company_map"),
        "{:?}",
        plan.remembered
    );
    assert!(!plan.decisions.company_map.contains_key(&key));
    // The planner binds the file's name to the draft on file, as it would with no memory.
    assert!(
        plan.setup_creates
            .as_ref()
            .is_none_or(|created| created.legal_entities == 0),
        "{:?}",
        plan.setup_creates
    );
}
