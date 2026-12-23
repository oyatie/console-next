// SPDX-License-Identifier: LicenseRef-Proprietary
//! Starting over leaves the import history its run ids, statuses, timestamps and counts, and
//! nothing a file or a person typed: no file name, column header, company, employee number, note
//! or former value. The history still reads. Synthetic data.

use console_hr_adapter_postgres::corrections::SecondPersonContext;
use console_hr_adapter_postgres::import::rollback::RollbackRequest;
use console_hr_adapter_postgres::import::run_record::RunListQuery;
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::harness::Importer;
use crate::setup_org::{count, dry, roster};
use crate::setup_start_over::importer;
use crate::setup_start_over_forget::{counts_of, history, traces};

const ROLLBACK_NOTE: &str = "Synthetic rollback note";
const REVIEW_NOTE: &str = "Synthetic reconcile note";
const FORMER: &str = "Synthetic former job";
/// What the history held that a file or a person typed.
const TYPED: [&str; 6] = [
    "two-entities.xlsx",
    "noted.xlsx",
    "Synthetic One Co.",
    ROLLBACK_NOTE,
    REVIEW_NOTE,
    FORMER,
];
type Kept = (
    Uuid,
    String,
    OffsetDateTime,
    Option<OffsetDateTime>,
    Option<OffsetDateTime>,
);

/// Each run's id, status and timestamps.
async fn runs(i: &Importer) -> Vec<Kept> {
    sqlx::query_as(
        "SELECT id, status, created_at, applied_at, rolled_back_at FROM data_import_runs \
          WHERE org_id = $1 ORDER BY created_at, id",
    )
    .bind(i.org())
    .fetch_all(&i.owner)
    .await
    .unwrap()
}

/// Rolls `run` back as the tenant's sole holder does during setup.
async fn roll_back(i: &Importer, run: Uuid) {
    let preview = (i.f.hr.preview_import_rollback(i.f.principal.clone(), run))
        .await
        .unwrap();
    let request = RollbackRequest {
        preview_digest: preview.preview_digest,
        acknowledged: true,
        reason_code: None,
        note: None,
        step_up: None,
    };
    let solo = SecondPersonContext {
        other_eligible_holders: 0,
        sole_holder_refuse: false,
        routed: false,
    };
    (i.f.hr
        .rollback_import(i.f.principal.clone(), run, request, None, solo))
    .await
    .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn starting_over_leaves_the_import_history_its_ids_statuses_timestamps_and_counts(
    pool: PgPool,
) {
    let i = importer(pool).await;
    let (applied, first) = dry(&i, "two-entities.xlsx", &roster(1)).await;
    i.apply(applied, &first.dry_run_digest).await.unwrap();
    // A second file applied, rolled back with a note, and a person's former value kept by it.
    let (noted, plan) = dry(&i, "noted.xlsx", &roster(20)).await;
    i.apply(noted, &plan.dry_run_digest).await.unwrap();
    roll_back(&i, noted).await;
    let (person, ..) = i.person("Synthetic Person 1").await;
    let mut tx = i.owner.begin().await.unwrap();
    // The note a rollback request carried, written past the run's guards as its command does.
    for statement in [
        "SET LOCAL session_replication_role = replica",
        "UPDATE data_import_runs SET rollback_note = $1 WHERE id = $2",
        "SET LOCAL session_replication_role = origin",
    ] {
        let query = sqlx::query(statement);
        let query = if statement.starts_with("UPDATE") {
            query.bind(ROLLBACK_NOTE).bind(noted)
        } else {
            query
        };
        query.execute(tx.as_mut()).await.unwrap();
    }
    sqlx::query(
        "INSERT INTO import_run_row_snapshots (org_id, run_id, employee_id, source_key, outcome, before) \
         VALUES ($1, $2, $3, 'seeded', 'UPDATED', jsonb_build_object('job', $4::TEXT))",
    )
    .bind(i.org())
    .bind(noted)
    .bind(person)
    .bind(FORMER)
    .execute(tx.as_mut())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO import_reconcile_checks (org_id, run_id, source_key, state, note, checked_by) \
         VALUES ($1, $2, 'seeded', 'NEEDS_CHECK', $3, $4)",
    )
    .bind(i.org())
    .bind(applied)
    .bind(REVIEW_NOTE)
    .bind(*i.f.principal.user_id.as_uuid())
    .execute(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    for text in TYPED {
        assert!(traces(&i, text).await > 0, "{text} is in the history");
    }
    let before = runs(&i).await;
    let (_, _, report) = history(&i, applied).await;

    let job = crate::setup_start_over::start_over(&i).await;
    assert_eq!(job.state, "done", "{:?}", job.error);

    for text in TYPED {
        assert_eq!(traces(&i, text).await, 0, "{text} is left in the history");
    }
    // The ids, statuses and timestamps stay (the applied run now rolled back), and the counts.
    let after = runs(&i).await;
    let ids = |runs: &[Kept]| runs.iter().map(|r| (r.0, r.2, r.3)).collect::<Vec<_>>();
    assert_eq!(ids(&after), ids(&before));
    assert!(after.iter().all(|r| r.1 == "ROLLED_BACK"), "{after:?}");
    assert_eq!(history(&i, applied).await.2, counts_of(&report));
    assert_eq!(
        count(
            &i,
            "SELECT count(*) FROM data_import_runs WHERE org_id = $1 \
               AND (mapping_profile <> '{}' OR rollback_note IS NOT NULL)"
        )
        .await,
        0
    );
    // The history reads.
    let (hr, me) = (&i.f.hr, || i.f.principal.clone());
    hr.import_runs(me(), RunListQuery::default()).await.unwrap();
    for run in [applied, noted] {
        hr.import_run(me(), run).await.unwrap();
    }
}
