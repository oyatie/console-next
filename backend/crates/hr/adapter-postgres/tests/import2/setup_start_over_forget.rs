// SPDX-License-Identifier: LicenseRef-Proprietary
//! Starting over forgets the roster the imports staged: every import row keeps its place and loses
//! its cells, the registration numbers and phones staged by a preview go, and a run not applied
//! can no longer be planned or applied; every run's dry run is cleared, so no name, address or
//! email typed into a file is left in import staging. A rolled-back run keeps its status and
//! report. Only the queued job's own transaction may forget, and only in setup. Synthetic data.

use console_hr_adapter_postgres::HrError;
use console_hr_adapter_postgres::import::reconcile::ReconcileRowsQuery;
use console_hr_adapter_postgres::import::run_record::RunListQuery;
use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_platform_db::{DbError, with_org_conn};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::harness::{Importer, decisions, table};
use crate::setup_org::{count, dry, roster};
use crate::setup_start_over::importer;

const STAGED: &[&[&str]] = &[
    &[
        "Employee Number",
        "Employee Name",
        "Hire Date",
        "Employment Type",
        "mobile",
        "Home address",
        "Personal email",
        "Remarks",
    ],
    &[
        "S-1",
        "Staged Person",
        "2024-03-04",
        "",
        "010-1234-5678",
        ADDRESS,
        EMAIL,
        "Moved to Seoul Gangnam-gu Synthetic-ro 1; staged.person@example.test",
    ],
];
// Province, then district: a home address the staged-facts store keeps where it exists.
const ADDRESS: &str = "Seoul Gangnam-gu Synthetic-ro 1";
const EMAIL: &str = "staged.person@example.test";
/// The names the files staged. Their address and email cells are dropped at the boundary here; a
/// store that keeps them (data_import_row_facts, where it exists) is scanned for them all the same.
const NAMES: [&str; 2] = ["Synthetic Person 1", "Staged Person"];
const TYPED: [&str; 4] = [NAMES[0], NAMES[1], ADDRESS, EMAIL];
const FILLED: &str = "SELECT count(*) FROM data_import_rows WHERE org_id = $1 \
    AND (raw_row <> '{}' OR canonical_row <> '{}' OR validation <> '{}')";
const IDENTITIES: &str = "SELECT count(*) FROM data_import_row_identities WHERE org_id = $1";
const PHONES: &str = "SELECT count(*) FROM data_import_row_phones WHERE org_id = $1";

/// Rows of the tenant in any import staging table (`data_import*`, `import*`) whose text holds
/// `text`.
pub(crate) async fn traces(i: &Importer, text: &str) -> i64 {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT c.relname::TEXT FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
          WHERE n.nspname = 'public' AND c.relkind IN ('r', 'p') \
            AND (c.relname LIKE 'data\\_import%' OR c.relname LIKE 'import\\_%') \
            AND EXISTS (SELECT 1 FROM pg_attribute a WHERE a.attrelid = c.oid AND a.attname = 'org_id')",
    )
    .fetch_all(&i.owner)
    .await
    .unwrap();
    let mut found = 0;
    for table in tables {
        found += sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM \"{table}\" t WHERE t.org_id = $1 AND strpos(t::TEXT, $2) > 0"
        )))
        .bind(i.org())
        .bind(text)
        .fetch_one(&i.owner)
        .await
        .unwrap();
    }
    found
}

/// What a report keeps after a start over: its counts, and no company.
pub(crate) fn counts_of(report: &Value) -> Value {
    let mut kept: serde_json::Map<String, Value> = (report.as_object().into_iter().flatten())
        .filter(|(_, v)| v.is_number())
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    if report.get("companies").is_some() {
        kept.insert("companies".into(), serde_json::json!([]));
    }
    Value::Object(kept)
}

/// A run's status, plan and report.
pub(crate) async fn history(i: &Importer, run: Uuid) -> (String, Value, Value) {
    sqlx::query_as(
        "SELECT status, dry_run_summary, apply_summary FROM data_import_runs WHERE id = $1",
    )
    .bind(run)
    .fetch_one(&i.owner)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn starting_over_forgets_the_staged_roster_and_no_run_left_can_be_applied(pool: PgPool) {
    let i = importer(pool).await;
    let (applied, first) = dry(&i, "two-entities.xlsx", &roster(1)).await;
    i.apply(applied, &first.dry_run_digest).await.unwrap();
    // One file only previewed, its registration numbers and phone staged; one planned, not applied.
    let previewed = i
        .preview(
            "staged.xlsx",
            &[table("Roster", 0, STAGED)],
            &WorkbookMappingRequest::default(),
        )
        .await
        .unwrap()
        .run_id;
    let (planned, plan) = dry(&i, "later.xlsx", &roster(10)).await;
    assert!(count(&i, IDENTITIES).await > 0 && count(&i, PHONES).await > 0);
    // Where the staged-facts store exists, the address and email are staged there too.
    let facts: bool =
        sqlx::query_scalar("SELECT to_regclass('public.data_import_row_facts') IS NOT NULL")
            .fetch_one(&i.owner)
            .await
            .unwrap();
    for text in if facts { &TYPED[..] } else { &NAMES[..] } {
        assert!(traces(&i, text).await > 0, "{text} is staged");
    }
    let rows = count(
        &i,
        "SELECT count(*) FROM data_import_rows WHERE org_id = $1",
    )
    .await;
    let (_, _, report_kept) = history(&i, applied).await;

    let job = crate::setup_start_over::start_over(&i).await;
    assert_eq!(job.state, "done", "{:?}", job.error);

    // Every row keeps its place and loses its cells; nothing staged is left.
    assert_eq!(
        (
            count(
                &i,
                "SELECT count(*) FROM data_import_rows WHERE org_id = $1"
            )
            .await,
            count(&i, FILLED).await,
            count(&i, IDENTITIES).await,
            count(&i, PHONES).await,
        ),
        (rows, 0, 0, 0)
    );
    for text in TYPED {
        assert_eq!(
            traces(&i, text).await,
            0,
            "{text} is left in import staging"
        );
    }
    // The runs not applied are failed with their plans cleared; the applied one is rolled back and
    // keeps its report's counts, its plan cleared too.
    for run in [previewed, planned] {
        let (status, summary, _) = history(&i, run).await;
        assert_eq!(
            (status.as_str(), summary),
            ("FAILED", serde_json::json!({}))
        );
    }
    assert_eq!(
        history(&i, applied).await,
        (
            "ROLLED_BACK".into(),
            serde_json::json!({}),
            counts_of(&report_kept)
        )
    );
    // Neither can be planned or applied again: each is refused, not faulted.
    let refused = |what: &str, error: Option<HrError>| {
        let error = error.unwrap_or_else(|| panic!("{what} was not refused"));
        assert!(error.status.is_client_error(), "{what}: {error:?}");
    };
    refused("dry run", i.try_dry_run(planned, decisions()).await.err());
    refused("dry run", i.try_dry_run(previewed, decisions()).await.err());
    refused("apply", i.apply(planned, &plan.dry_run_digest).await.err());
    // The import history reads every emptied run: the list, each run's record, rollback view and
    // reconcile view answer, or refuse with a 4xx, never a fault.
    let (hr, me) = (&i.f.hr, || i.f.principal.clone());
    hr.import_runs(me(), RunListQuery::default()).await.unwrap();
    let read = |what: &str, error: Option<HrError>| {
        assert!(
            error.as_ref().is_none_or(|e| e.status.is_client_error()),
            "{what}: {error:?}"
        );
    };
    for run in [applied, previewed, planned] {
        read("record", hr.import_run(me(), run).await.err());
        read(
            "rollback view",
            hr.preview_import_rollback(me(), run).await.err(),
        );
        read("reconcile", hr.import_reconcile(me(), run).await.err());
        let rows = hr.import_reconcile_rows(me(), run, ReconcileRowsQuery::default());
        read("reconcile rows", rows.await.err());
    }
    assert_eq!(
        count(
            &i,
            "SELECT count(*) FROM employees WHERE org_id = $1 AND voided_at IS NULL"
        )
        .await,
        0
    );
}

/// Calls the forgetting as the runtime does, naming `job` as the transaction's start-over job.
async fn forget(i: &Importer, job: Option<Uuid>) -> Result<i32, DbError> {
    with_org_conn::<_, _, DbError>(&i.f.rt, i.f.principal.org_id, move |tx| {
        Box::pin(async move {
            if let Some(job) = job {
                sqlx::query("SELECT set_config('app.setup_reset_job', $1, true)")
                    .bind(job.to_string())
                    .execute(tx.as_mut())
                    .await?;
            }
            Ok(sqlx::query_scalar("SELECT setup_reset_forget_imports()")
                .fetch_one(tx.as_mut())
                .await?)
        })
    })
    .await
}

/// Only the queued job's own transaction forgets, only in setup and only once no import is applied.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn only_the_queued_jobs_own_transaction_forgets_and_only_in_setup(pool: PgPool) {
    let i = importer(pool).await;
    let (run, plan) = dry(&i, "two-entities.xlsx", &roster(1)).await;
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    let filled = count(&i, FILLED).await;
    assert!(filled > 0);
    let refused = |result: Result<i32, DbError>, why: &str| {
        let error = result.unwrap_err().to_string();
        assert!(error.contains(why), "{error}");
    };
    refused(forget(&i, None).await, "queued start-over job");
    let queued: Uuid = sqlx::query_scalar(
        "INSERT INTO setup_resets (org_id, state, counts, requested_by, principal) \
         VALUES ($1, 'queued', '{}', $2, '{}') RETURNING id",
    )
    .bind(i.org())
    .bind(*i.f.principal.user_id.as_uuid())
    .fetch_one(&i.owner)
    .await
    .unwrap();
    // Another transaction while the job is queued, and one naming a job that is not queued.
    refused(forget(&i, None).await, "queued start-over job");
    refused(
        forget(&i, Some(Uuid::new_v4())).await,
        "queued start-over job",
    );
    // The job's own transaction, before its rollbacks: an applied import keeps its rows.
    refused(forget(&i, Some(queued)).await, "roll it back first");
    i.operating().await;
    refused(forget(&i, Some(queued)).await, "while the tenant sets up");
    assert_eq!(count(&i, FILLED).await, filled, "nothing forgotten");
    // The runtime cannot empty a row itself either.
    let direct = with_org_conn::<_, _, DbError>(&i.f.rt, i.f.principal.org_id, |tx| {
        Box::pin(async move {
            sqlx::query("SELECT set_config('app.import_rows_forgetting', 'on', true)")
                .execute(tx.as_mut())
                .await?;
            Ok(sqlx::query("UPDATE data_import_rows SET raw_row = '{}', canonical_row = '{}', validation = '{}'")
                .execute(tx.as_mut())
                .await?
                .rows_affected())
        })
    })
    .await;
    assert!(direct.is_err(), "{direct:?}");
    // Nor can any other role that may update the table: only the definer's owner empties a row.
    let probe = format!("so_probe_{}", Uuid::new_v4().simple());
    let mut tx = i.owner.begin().await.unwrap();
    for statement in [
        format!("CREATE ROLE {probe} NOLOGIN"),
        format!("GRANT SELECT, UPDATE ON data_import_rows TO {probe}"),
        format!("SET LOCAL ROLE {probe}"),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(statement))
            .execute(tx.as_mut())
            .await
            .unwrap();
    }
    sqlx::query(
        "SELECT set_config('app.current_org', $1, true), \
                set_config('app.import_rows_forgetting', 'on', true)",
    )
    .bind(i.org().to_string())
    .execute(tx.as_mut())
    .await
    .unwrap();
    let emptied = sqlx::query(
        "UPDATE data_import_rows SET raw_row = '{}', canonical_row = '{}', validation = '{}'",
    )
    .execute(tx.as_mut())
    .await
    .unwrap_err()
    .to_string();
    assert!(emptied.contains("append-only"), "{emptied}");
    tx.rollback().await.unwrap();
    assert_eq!(count(&i, FILLED).await, filled, "nothing forgotten");
}
