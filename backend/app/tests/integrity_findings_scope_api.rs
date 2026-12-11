// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#[path = "support/http.rs"]
mod http;
#[path = "support/integrity.rs"]
mod integrity;

#[cfg(feature = "integrity")]
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn branch_scoping_and_self_finding_exclusion_are_enforced(pool: sqlx::PgPool) {
    use ::http::StatusCode;
    use integrity::{FINDINGS, enroll_integrity, grant_integrity};
    use serde_json::json;
    use uuid::Uuid;

    let (org, admin) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    enroll_integrity(&pool, org).await;
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (org_id,id,needs_confirmation,created_change_mode) \
         VALUES ($1,gen_random_uuid(),true,'MIGRATION') RETURNING id",
    )
    .bind(org)
    .fetch_one(&pool)
    .await
    .unwrap();
    let region: Uuid =
        sqlx::query_scalar("INSERT INTO regions (org_id,name) VALUES ($1,'KR') RETURNING id")
            .bind(org)
            .fetch_one(&pool)
            .await
            .unwrap();
    let branch_a: Uuid = sqlx::query_scalar(
        "INSERT INTO branches (org_id,region_id,name) VALUES ($1,$2,'Branch A') RETURNING id",
    )
    .bind(org)
    .bind(region)
    .fetch_one(&pool)
    .await
    .unwrap();
    let branch_b: Uuid = sqlx::query_scalar(
        "INSERT INTO branches (org_id,region_id,name) VALUES ($1,$2,'Branch B') RETURNING id",
    )
    .bind(org)
    .bind(region)
    .fetch_one(&pool)
    .await
    .unwrap();
    let wp_a: Uuid = sqlx::query_scalar(
        "INSERT INTO workplaces (org_id,id,legal_entity_id,default_branch_id,needs_confirmation,created_change_mode) \
         VALUES ($1,gen_random_uuid(),$2,$3,true,'MIGRATION') RETURNING id",
    )
    .bind(org)
    .bind(entity)
    .bind(branch_a)
    .fetch_one(&pool)
    .await
    .unwrap();

    let branch_reviewer = http::add_user(&pool, org, &["MEMBER"]).await;
    let tenant_reviewer = http::add_user(&pool, org, &["MEMBER"]).await;
    grant_integrity(
        &pool,
        org,
        admin,
        branch_reviewer,
        &["view", "approve"],
        Some(wp_a),
    )
    .await;
    grant_integrity(
        &pool,
        org,
        admin,
        tenant_reviewer,
        &["view", "approve"],
        None,
    )
    .await;

    let seed = |eid: &'static str, br: Option<Uuid>, subj: Option<Uuid>| {
        sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO governance_findings (org_id,detector_id,entity_type,entity_id,branch_id,subject_user_id,score,severity,detected_at,evidence) \
             VALUES ($1,'anomaly.self_approval','attendance_month_close',$2,$3,$4,1,'HIGH',now(),'{}') RETURNING id",
        )
        .bind(org)
        .bind(eid)
        .bind(br)
        .bind(subj)
        .fetch_one(&pool)
    };
    let f_branch_a = seed("E-A", Some(branch_a), Some(*admin.as_uuid()))
        .await
        .unwrap();
    let f_branch_b = seed("E-B", Some(branch_b), Some(*admin.as_uuid()))
        .await
        .unwrap();
    let f_tenant = seed("E-T", None, Some(*admin.as_uuid())).await.unwrap();
    let f_self = seed("E-SELF", Some(branch_a), Some(*branch_reviewer.as_uuid()))
        .await
        .unwrap();

    let b_ctx = http::ctx(&pool, org, branch_reviewer, &["MEMBER"], None).await;
    let (s, rows) = b_ctx.call("GET", FINDINGS, None).await;
    assert_eq!(s, StatusCode::OK, "{rows}");
    let ids: Vec<&str> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec![f_branch_a.to_string()]);
    for blocked in [f_branch_b, f_tenant, f_self] {
        let route = format!("{FINDINGS}/{blocked}/triage");
        assert_eq!(
            b_ctx
                .call("POST", &route, Some(json!({"status":"REVIEWED"})))
                .await
                .0,
            StatusCode::FORBIDDEN
        );
    }
    let ok_route = format!("{FINDINGS}/{f_branch_a}/triage");
    assert_eq!(
        b_ctx
            .call("POST", &ok_route, Some(json!({"status":"REVIEWED"})))
            .await
            .0,
        StatusCode::OK
    );

    let t_ctx = http::ctx(&pool, org, tenant_reviewer, &["MEMBER"], None).await;
    let (s, all_rows) = t_ctx.call("GET", FINDINGS, None).await;
    assert_eq!(s, StatusCode::OK, "{all_rows}");
    assert_eq!(all_rows.as_array().unwrap().len(), 4);
    let t_route = format!("{FINDINGS}/{f_tenant}/triage");
    assert_eq!(
        t_ctx
            .call("POST", &t_route, Some(json!({"status":"REVIEWED"})))
            .await
            .0,
        StatusCode::OK
    );
}
