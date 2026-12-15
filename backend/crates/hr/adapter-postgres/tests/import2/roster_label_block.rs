// SPDX-License-Identifier: LicenseRef-Proprietary
//! A label-block roster planned as suggested: two people, and eight template rows that
//! hold only a running number and formula results raise nothing.

use console_hr_domain::import::detect::WorkbookMappingRequest;
use sqlx::PgPool;

use crate::harness::synthetic_identity::synthetic_rrn;
use crate::harness::{decisions, importer};

#[path = "../../src/import/roster_label_block_sheet.rs"]
mod roster;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_label_block_roster_plans_its_two_people_and_holds_no_template_row(pool: PgPool) {
    let i = importer(pool).await;
    let rrns = [synthetic_rrn("Max Kim"), synthetic_rrn("Ann Lee")];
    let sheet = roster::sheet([&rrns[0], &rrns[1]]);
    let run = i
        .preview("roster.xlsx", &[sheet], &WorkbookMappingRequest::default())
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, decisions()).await;
    assert_eq!((plan.candidate_rows, plan.preserved_rows), (2, 8));
    let template = 8..=15;
    assert!(
        plan.rows.iter().all(|r| !template.contains(&r.row)),
        "{:?}",
        plan.rows
    );
    assert!(
        plan.review
            .items
            .iter()
            .all(|item| item.row.is_none_or(|row| !template.contains(&row))),
        "{:?}",
        plan.review.items
    );
    let summaries = plan
        .review
        .items
        .iter()
        .filter(|item| item.reason == "summary_row_skipped");
    assert!(summaries.count() <= 1, "{:?}", plan.review.items);
    for person in &plan.rows {
        assert!(
            person.refusal_code.is_none(),
            "{} {:?}",
            person.row,
            person.refusal_code
        );
    }
}
