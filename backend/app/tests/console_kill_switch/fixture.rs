// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

pub(super) async fn seed_branch(
    pool: &PgPool,
    region_name: &str,
    branch_name: &str,
) -> Result<BranchId, sqlx::Error> {
    let region_id: uuid::Uuid =
        sqlx::query_scalar("INSERT INTO regions (name, org_id) VALUES ($1, $2) RETURNING id")
            .bind(region_name)
            .bind(*OrgId::one().as_uuid())
            .fetch_one(pool)
            .await?;
    let branch_id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO branches (region_id, name, org_id) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(region_id)
    .bind(branch_name)
    .bind(*OrgId::one().as_uuid())
    .fetch_one(pool)
    .await?;
    Ok(BranchId::from_uuid(branch_id))
}

pub(super) async fn seed_user_with_branch(
    pool: &PgPool,
    user_id: UserId,
    role: &str,
    branch_id: BranchId,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO users (id, display_name, roles, org_id) VALUES ($1, $2, $3, $4)")
        .bind(*user_id.as_uuid())
        .bind(format!("Console User {role}"))
        .bind(Vec::from([role]))
        .bind(*OrgId::one().as_uuid())
        .execute(pool)
        .await?;
    sqlx::query("INSERT INTO user_branches (user_id, branch_id, org_id) VALUES ($1, $2, $3)")
        .bind(*user_id.as_uuid())
        .bind(*branch_id.as_uuid())
        .bind(*OrgId::one().as_uuid())
        .execute(pool)
        .await?;
    Ok(())
}

pub(super) async fn seed_org_runtime_flag(
    pool: &PgPool,
    flag_key: &str,
    enabled: bool,
    actor: UserId,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        INSERT INTO org_runtime_flags (org_id, flag_key, enabled, rollout_note, set_by)
        VALUES ($1, $2, $3, 'test rollout enabled', $4)
        "#,
    )
    .bind(*OrgId::one().as_uuid())
    .bind(flag_key)
    .bind(enabled)
    .bind(*actor.as_uuid())
    .execute(pool)
    .await?;
    Ok(())
}

pub(super) async fn seed_user_console_opt_in(
    pool: &PgPool,
    user_id: UserId,
    opt_in: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        INSERT INTO user_feature_preferences (
            org_id, user_id, feature_key, preferences_json, schema_version
        ) VALUES ($1, $2, 'console_rollout', $3, 1)
        "#,
    )
    .bind(*OrgId::one().as_uuid())
    .bind(*user_id.as_uuid())
    .bind(json!({ "opt_in": opt_in }))
    .execute(pool)
    .await?;
    Ok(())
}

/// The deploy runbook's statement: the operator's row, with no tenant user in `set_by`.
pub(super) async fn operator_kill_switch(pool: &PgPool, enabled: bool) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(OrgId::one().as_uuid().to_string())
        .execute(tx.as_mut())
        .await?;
    sqlx::query(
        r#"
        INSERT INTO org_runtime_flags (org_id, flag_key, enabled, rollout_note)
        VALUES ($1, 'console_legacy_kill_switch', $2, 'change reference')
        ON CONFLICT (org_id, flag_key) DO UPDATE
            SET enabled = EXCLUDED.enabled, rollout_note = EXCLUDED.rollout_note, set_by = NULL
        "#,
    )
    .bind(*OrgId::one().as_uuid())
    .bind(enabled)
    .execute(tx.as_mut())
    .await?;
    tx.commit().await
}

pub(super) async fn get_json(
    service: axum::Router,
    uri: &str,
    token: &str,
    expected: StatusCode,
) -> Value {
    let response = service
        .oneshot(
            Request::builder()
                .uri(uri)
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), expected);
    body_json(response).await
}

pub(super) async fn post_json(
    service: axum::Router,
    uri: &str,
    token: &str,
    body: Value,
    expected: StatusCode,
) -> Value {
    let response = service
        .oneshot(
            Request::builder()
                .uri(uri)
                .method("POST")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), expected);
    body_json(response).await
}

async fn body_json(response: http::Response<Body>) -> Value {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}
