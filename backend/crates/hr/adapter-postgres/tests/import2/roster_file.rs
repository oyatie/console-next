// SPDX-License-Identifier: LicenseRef-Proprietary
//! The roster file people download is one they can load again: every column is known, nothing
//! about it is asked and nobody changes. People and companies are synthetic.

use console_hr_adapter_postgres::directory::read_export::ExportPurposeQuery;
use console_hr_domain::import::form::{form_option_word, korean_heading};
use futures::StreamExt;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::harness::{Importer, importer};
use crate::setup_org::{dry, roster};

async fn downloaded(i: &Importer, query: Value) -> Vec<Vec<String>> {
    let purpose = ExportPurposeQuery {
        export_purpose: Some("INTERNAL_REVIEW".into()),
        layout: None,
        columns: None,
    };
    let query = serde_json::from_value(query).unwrap();
    let (_, chunks) = (i.f.hr)
        .export_employees_csv(i.f.principal.clone(), query, purpose)
        .await
        .unwrap();
    let body = chunks
        .map(Result::unwrap)
        .collect::<Vec<_>>()
        .await
        .concat();
    (body.trim_start_matches('\u{feff}').trim_end().split("\r\n"))
        .map(|line| line.split(',').map(str::to_owned).collect())
        .collect()
}

/// The first person's cell under the column of `key`.
fn of(file: &[Vec<String>], key: &str) -> String {
    let at = (file[0].iter()).position(|h| Some(h.as_str()) == korean_heading(key));
    file[1][at.unwrap()].clone()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_downloaded_roster_loads_again_and_changes_nobody(pool: PgPool) {
    let mut i = importer(pool.clone()).await;
    let mut rows = roster(1);
    rows[0].push("employment_type".into());
    for row in &mut rows[1..] {
        row.push("CONTRACT".into());
    }
    let (run, plan) = dry(&i, "first.xlsx", &rows).await;
    i.apply(run, &plan.dry_run_digest).await.unwrap();

    let file = downloaded(&i, json!({})).await;
    let cell = |key: &str| of(&file, key);
    for (key, code) in [
        ("employment_type", "CONTRACT"),
        ("employment_status", "ACTIVE"),
    ] {
        assert_eq!(Some(cell(key).as_str()), form_option_word(key, code));
    }
    assert!(
        ["company", "workplace", "hire_date"]
            .iter()
            .all(|key| !cell(key).is_empty())
    );

    // The file as it is: the fixture must not put a registration number into it.
    i.add_identity = false;
    let (_, again) = dry(&i, "again.xlsx", &file).await;
    assert_eq!((again.unchanged_rows, again.candidate_rows), (4, 4));
    assert_eq!(again.review.count, 0, "{:?}", again.review.items);

    // The company and the workplace are the assigned ones, not what an earlier file called them.
    let today = sqlx::query_scalar::<_, String>(
        "UPDATE employees SET company = 'Unknown', worksite_name = NULL \
             WHERE org_id = $1 RETURNING entity_today()::text",
    )
    .bind(*i.f.principal.org_id.as_uuid())
    .fetch_all(&pool)
    .await
    .unwrap()
    .swap_remove(0);
    for query in [json!({}), json!({"as_of": today})] {
        let later = downloaded(&i, query).await;
        for key in ["company", "workplace"] {
            assert_eq!(of(&later, key), cell(key));
        }
    }
}
