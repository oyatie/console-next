// SPDX-License-Identifier: LicenseRef-Proprietary
//! Isolated scale qualification. Keep the small CI cases independent of this
//! workload. Use SQLx's disposable database and the normal registration writer.
use std::time::{Duration, Instant};

use sqlx::PgPool;
use uuid::Uuid;

use crate::bulk_job::{ACT, consistent, fixture, submit};
use crate::bulk_job_selection::{by_filter, roster_stamp};
use crate::fixture::Fixture;
use crate::registration_hires::hire_batch;

async fn place_people(pool: &PgPool, f: &Fixture, n: usize) {
    let org = *f.principal.org_id.as_uuid();
    // rls-arming: ok owner builds synthetic topology, then leaves all operations to console_rt.
    let mut tx = pool.begin().await.unwrap();
    let sites: Vec<Uuid> = sqlx::query_scalar(
        "WITH entities AS (
          INSERT INTO legal_entities (org_id,id,needs_confirmation,created_change_mode)
          SELECT $1,gen_random_uuid(),true,'MIGRATION' FROM generate_series(1,50) RETURNING id
        ), numbered AS (SELECT id,row_number() OVER (ORDER BY id) AS n FROM entities),
        branches_added AS (
          INSERT INTO branches (region_id,name,org_id)
          SELECT b.region_id,'Enterprise ' || i,$1 FROM branches b CROSS JOIN generate_series(1,550) i
          WHERE b.id=$2 AND b.org_id=$1 RETURNING id
        ), sites AS (SELECT id,row_number() OVER (ORDER BY id) AS n FROM branches_added)
        INSERT INTO workplaces (org_id,id,legal_entity_id,default_branch_id,needs_confirmation,created_change_mode)
        SELECT $1,gen_random_uuid(),e.id,s.id,true,'MIGRATION'
        FROM sites s JOIN numbered e ON e.n=1+(s.n-1)%50 RETURNING id",
    ).bind(org).bind(f.branch).fetch_all(tx.as_mut()).await.unwrap();
    assert_eq!(sites.len(), 550);
    sqlx::query(
        "WITH people AS (SELECT id,hire_on,row_number() OVER (ORDER BY id) AS n FROM employees WHERE org_id=$1)
         INSERT INTO employment_assignments (org_id,employee_id,legal_entity_id,workplace_id,valid_from,cause,actor_id,command_id)
         SELECT $1,p.id,w.legal_entity_id,w.id,p.hire_on,'HIRE',$3,gen_random_uuid()
         FROM people p JOIN workplaces w ON w.org_id=$1 AND w.id=($2::uuid[])[1+(p.n-1)%550]",
    ).bind(org).bind(sites).bind(f.principal.user_id.as_uuid()).execute(tx.as_mut()).await.unwrap();
    let shape: (i64,i64,i64) = sqlx::query_as(
        "SELECT count(DISTINCT employee_id),count(DISTINCT legal_entity_id),count(DISTINCT workplace_id)
         FROM employment_assignments WHERE org_id=$1 AND superseded_at IS NULL",
    ).bind(org).fetch_one(tx.as_mut()).await.unwrap();
    assert_eq!(shape, (i64::try_from(n).unwrap(), 50, 550));
    tx.commit().await.unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
#[ignore = "owner=hr; reason=isolated 50000-person load test; expires=2027-01-18"]
async fn enterprise_workforce_snapshot_and_live_progress(pool: PgPool) {
    const PEOPLE: usize = 50_000;
    const BATCH: usize = 1_000;
    let f = fixture(pool.clone()).await;
    let seed = Instant::now();
    for start in (0..PEOPLE).step_by(BATCH) {
        hire_batch(&f, start, BATCH).await;
        if start % 10_000 == 0 {
            eprintln!(
                "registered {} people in {:?}",
                start + BATCH,
                seed.elapsed()
            );
        }
    }
    place_people(&pool, &f, PEOPLE).await;
    let start = Instant::now();
    let stamp = roster_stamp(&f, &f.principal).await;
    let preview = start.elapsed();
    let submitted = Instant::now();
    let key = "enterprise-setup-cancel-all";
    let (job, created) = submit(&f, key, by_filter(PEOPLE, &stamp)).await.unwrap();
    let acceptance = submitted.elapsed();
    eprintln!(
        "preview {preview:?}, submission {acceptance:?}, total {:?}",
        start.elapsed()
    );
    assert!(created);
    assert_eq!(job.total, 50_000);
    let (replay, repeated) = submit(&f, key, by_filter(PEOPLE, &stamp)).await.unwrap();
    assert_eq!((replay.id, repeated), (job.id, false));

    let drive = f.hr.drive_bulk_jobs(f.principal.org_id, ACT);
    tokio::pin!(drive);
    let mut previous = 0;
    let mut reads = Vec::new();
    let mut interval = tokio::time::interval(Duration::from_millis(250));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _ = &mut drive => break,
            _ = interval.tick() => {
                let since = Instant::now();
                let receipt = f.hr.bulk_job(&f.principal, job.id).await.unwrap();
                reads.push(since.elapsed());
                assert!(receipt.done >= previous);
                assert_eq!(receipt.done + receipt.pending + receipt.refused + receipt.failed, job.total);
                if receipt.done / 5_000 != previous / 5_000 {
                    eprintln!("{} completed in {:?}", receipt.done, start.elapsed());
                }
                previous = receipt.done;
            }
        }
    }
    reads.sort_unstable();
    assert!(!reads.is_empty());
    let p99 = reads[(reads.len() * 99).div_ceil(100) - 1];
    eprintln!(
        "job elapsed {:?}, {} progress reads, p99 {p99:?}",
        start.elapsed(),
        reads.len()
    );
    assert_eq!(consistent(&pool, &f, job.id).await, 50_000);
    assert!(acceptance < Duration::from_millis(500));
    assert!(p99 < Duration::from_millis(500));
}
