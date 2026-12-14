// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#[path = "support/http.rs"]
mod http;
#[path = "support/integrity.rs"]
mod integrity;

use ::http::StatusCode;
use integrity::{FINDINGS, enroll_integrity, grant_integrity};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_register_matches_cedar_grants_enrollment_and_opt_out(pool: PgPool) {
    let (org, executive) = http::tenant(&pool, &["EXECUTIVE"]).await;
    let admin = http::add_user(&pool, org, &["ADMIN"]).await;
    let reader = http::add_user(&pool, org, &["MEMBER"]).await;
    grant_integrity(&pool, org, executive, reader, &["view"], None).await;

    let reader_ctx = http::ctx(&pool, org, reader, &["MEMBER"], None).await;
    let (s, authz) = reader_ctx.call("GET", "/api/v1/me/authz", None).await;
    assert_eq!(s, StatusCode::OK, "{authz}");
    for cap in ["served_integrity_findings", "served_integrity_triage"] {
        assert!(
            !authz["capabilities"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["feature"] == cap)
        );
    }
    let denied = if cfg!(feature = "integrity") {
        StatusCode::FORBIDDEN
    } else {
        StatusCode::NOT_FOUND
    };
    assert_eq!(reader_ctx.call("GET", FINDINGS, None).await.0, denied);

    enroll_integrity(&pool, org).await;
    for (actor, role) in [(executive, "EXECUTIVE"), (admin, "ADMIN")] {
        let ctx = http::ctx(&pool, org, actor, &[role], None).await;
        let (status, result) = ctx.call("GET", "/api/v1/me/authz", None).await;
        assert_eq!(status, StatusCode::OK, "{result}");
        for cap in ["served_integrity_findings", "served_integrity_triage"] {
            assert!(
                !result["capabilities"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|r| r["feature"] == cap)
            );
        }
        assert_eq!(ctx.call("GET", FINDINGS, None).await.0, denied);
    }

    let (s, authz) = reader_ctx.call("GET", "/api/v1/me/authz", None).await;
    assert_eq!(s, StatusCode::OK, "{authz}");
    let has = |cap: &str| {
        authz["capabilities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["feature"] == cap)
    };
    assert_eq!(
        has("served_integrity_findings"),
        cfg!(feature = "integrity")
    );
    assert!(!has("served_integrity_triage"));
    let (s, rows) = reader_ctx.call("GET", FINDINGS, None).await;
    assert_eq!(
        s,
        if cfg!(feature = "integrity") {
            StatusCode::OK
        } else {
            StatusCode::NOT_FOUND
        }
    );
    if s == StatusCode::OK {
        assert_eq!(rows, json!([]));
        let triage = format!("{FINDINGS}/{}/triage", Uuid::new_v4());
        assert_eq!(
            reader_ctx
                .call("POST", &triage, Some(json!({"status":"REVIEWED"})))
                .await
                .0,
            StatusCode::FORBIDDEN
        );
    }

    sqlx::query(
        "INSERT INTO tenant_setting_overrides (org_id, key, value, set_by, reason_code) \
         VALUES ($1, 'module.integrity.enabled', 'false'::jsonb, $2, 'TEST')",
    )
    .bind(org)
    .bind(executive.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    let (s, authz) = reader_ctx.call("GET", "/api/v1/me/authz", None).await;
    assert_eq!(s, StatusCode::OK, "{authz}");
    assert!(
        !authz["capabilities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["feature"] == "served_integrity_findings")
    );
    assert_eq!(reader_ctx.call("GET", FINDINGS, None).await.0, denied);
}

#[cfg(feature = "integrity")]
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn two_reviewers_racing_on_one_open_finding_leave_one_decision(pool: PgPool) {
    let (org, grantor) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    let reviewer = http::add_user(&pool, org, &["SUPER_ADMIN"]).await;
    let second = http::add_user(&pool, org, &["EXECUTIVE"]).await;
    let (foreign_org, foreign_grantor) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    let foreign_reviewer = http::add_user(&pool, foreign_org, &["EXECUTIVE"]).await;
    enroll_integrity(&pool, org).await;
    enroll_integrity(&pool, foreign_org).await;
    grant_integrity(&pool, org, grantor, reviewer, &["view", "approve"], None).await;
    grant_integrity(&pool, org, grantor, second, &["view", "approve"], None).await;
    grant_integrity(
        &pool,
        foreign_org,
        foreign_grantor,
        foreign_reviewer,
        &["view", "approve"],
        None,
    )
    .await;
    let insert = |org| {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO governance_findings (org_id,detector_id,entity_type,entity_id,score,severity,detected_at,evidence) \
             VALUES ($1,'anomaly.price_outlier','purchase','P-17',1,'HIGH',now(),'{}') RETURNING id",
        )
        .bind(org)
        .fetch_one(&pool)
    };
    let id = insert(org).await.unwrap();
    let foreign = insert(foreign_org).await.unwrap();
    let a = http::ctx(&pool, org, reviewer, &["SUPER_ADMIN"], None).await;
    let b = http::ctx(&pool, org, second, &["EXECUTIVE"], None).await;
    let other = http::ctx(&pool, foreign_org, foreign_reviewer, &["EXECUTIVE"], None).await;
    let (status, list) = a.call("GET", FINDINGS, None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["id"], id.to_string());
    let route = format!("{FINDINGS}/{id}/triage");
    assert_eq!(
        other
            .call("POST", &route, Some(json!({"status":"REVIEWED"})))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        a.call("POST", &route, Some(json!({"status":"DISMISSED"})))
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let mut lock = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM governance_findings WHERE id=$1 FOR UPDATE")
        .bind(id)
        .fetch_one(lock.as_mut())
        .await
        .unwrap();
    let note = "界".repeat(2000);
    let first = a.call(
        "POST",
        &route,
        Some(json!({"status":"REVIEWED","memo":note})),
    );
    let second = b.call(
        "POST",
        &route,
        Some(json!({"status":"DISMISSED","memo":note})),
    );
    let unlock = async {
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                let count: i64 = sqlx::query_scalar(
                    "SELECT count(*) FROM pg_stat_activity WHERE datname=current_database() AND wait_event_type='Lock' AND query LIKE '%governance_findings%'",
                )
                .fetch_one(&pool)
                .await
                .unwrap();
                if count >= 2 {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
        })
        .await
        .expect("both reviewers should be waiting on this finding");
        lock.commit().await.unwrap();
    };
    let (one, two, ()) = tokio::join!(first, second, unlock);
    let mut statuses = [one.0, two.0];
    statuses.sort();
    assert_eq!(
        statuses,
        [StatusCode::OK, StatusCode::CONFLICT],
        "{one:?} {two:?}"
    );
    let wins: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE org_id=$1 AND action='anomaly.finding.triage'",
    )
    .bind(org)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(wins, 1);
    let (_, rows) = other.call("GET", FINDINGS, None).await;
    assert_eq!(rows[0]["id"], foreign.to_string());
    assert_eq!(rows[0]["status"], "OPEN");
}
