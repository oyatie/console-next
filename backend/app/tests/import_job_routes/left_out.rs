// SPDX-License-Identifier: LicenseRef-Proprietary
//! An applied import names each change it left out in every answer that carries its report: the one
//! that comes within the grace, the one to the same apply sent again, and the one read later.
//! Whatever cannot be named is not applied.

use axum::body::{Body, to_bytes};
use http::{Request, StatusCode, header};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use super::fixture::{person, planned_table};
use super::harness::{Caller, keys, router, token, user};
use super::{Out, completed_job, e, planned};

/// The day somebody on file left, by a second list.
const LEAVES: &str = "2026-06-30";

struct Imports {
    ops: Caller,
    /// Of somebody on file, with a day they left that no import records.
    run: Uuid,
    digest: String,
}

async fn imports(pool: &PgPool) -> Out<Imports> {
    let org = Uuid::new_v4();
    sqlx::query("INSERT INTO organizations (id, slug, name) VALUES ($1, $2, 'Left out')")
        .bind(org)
        .bind(format!("left-{}", &org.simple().to_string()[..12]))
        .execute(pool)
        .await
        .map_err(e)?;
    let keys = keys();
    let ops_id = user(pool, org, "SUPER_ADMIN").await;
    let ops = Caller {
        service: router(pool, &keys).await,
        token: Some(token(pool, &keys, org, ops_id, "SUPER_ADMIN").await),
    };
    let (run, digest) = planned(pool, org, ops_id).await?;
    let (status, first) = apply(&ops, run, &digest, false).await?;
    assert_eq!(status, StatusCode::OK, "{first}");
    // The same person again, now that they are on file, with the day they left.
    let mut left = person(0);
    left.push(LEAVES.into());
    let (run, digest) = planned_table(pool, org, ops_id, "d", vec![left]).await?;
    Ok(Imports { ops, run, digest })
}

async fn apply(ops: &Caller, run: Uuid, digest: &str, prefer: bool) -> Out<(StatusCode, Value)> {
    let bearer = format!("Bearer {}", ops.token.clone().unwrap_or_default());
    let mut request = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/employees/import/{run}/apply"))
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, bearer);
    if prefer {
        request = request.header("prefer", "respond-async");
    }
    let request = request
        .body(Body::from(json!({ "dry_run_digest": digest }).to_string()))
        .map_err(e)?;
    let answer = ops.service.clone().oneshot(request).await.map_err(e)?;
    let status = answer.status();
    let bytes = to_bytes(answer.into_body(), usize::MAX).await.map_err(e)?;
    Ok((status, serde_json::from_slice(&bytes).map_err(e)?))
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn every_answer_of_an_import_names_the_changes_it_left_out(pool: PgPool) -> Out<()> {
    let _slots = crate::driver_slots::every_driver_slot().await;
    let Imports { ops, run, digest } = imports(&pool).await?;

    let (status, answered) = apply(&ops, run, &digest, true).await?;
    let read = format!("/api/v1/employees/import/{run}/apply");
    let later = completed_job(&ops, &read).await["report"].clone();
    let left = &later["held_rows"][0]["deferred"][0];
    assert_eq!(
        (&left["field"], &left["to"], &left["route"]),
        (&json!("exit_date"), &json!(LEAVES), &json!("exit_case")),
        "{later}"
    );
    // A slow machine may take longer than the grace; the answer is then the job read above.
    if status == StatusCode::OK {
        assert_eq!(answered, later);
    }
    for prefer in [true, false] {
        let again = apply(&ops, run, &digest, prefer).await?;
        assert_eq!(again, (StatusCode::OK, later.clone()), "async: {prefer}");
    }
    Ok(())
}

/// A refusal says that nothing was written: an import that stands never answers one because its
/// result could not be read.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_import_that_cannot_name_what_it_left_out_writes_nothing(pool: PgPool) -> Out<()> {
    let _slots = crate::driver_slots::every_driver_slot().await;
    let Imports { ops, run, digest } = imports(&pool).await?;
    sqlx::query(
        "UPDATE data_import_runs SET dry_run_summary = \
           jsonb_set(dry_run_summary, '{rows,0,deferred}', '[{\"field\": \"exit_date\"}]') WHERE id = $1",
    )
    .bind(run)
    .execute(&pool)
    .await
    .map_err(e)?;
    for prefer in [true, false] {
        let (status, body) = apply(&ops, run, &digest, prefer).await?;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
        let stands: String =
            sqlx::query_scalar("SELECT status FROM data_import_runs WHERE id = $1")
                .bind(run)
                .fetch_one(&pool)
                .await
                .map_err(e)?;
        assert_eq!(stands, "DRY_RUN", "async: {prefer}");
    }
    Ok(())
}
