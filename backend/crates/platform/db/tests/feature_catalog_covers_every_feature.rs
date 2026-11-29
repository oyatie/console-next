#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

//! Every shipped `Feature` must be grantable.
//!
//! `policy_role_permissions.feature_key` FKs to `feature_catalog` (0065), so a `Feature` with no
//! catalog row cannot be granted to any tenant role — whatever the compile-time matrix says it
//! permits. That failure is silent in both directions: nothing panics, no route 500s, the
//! capability simply cannot be handed to anyone.
//!
//! Eleven keys were in exactly that state until migration 0209, including `payroll_run_read` and
//! `payroll_run_manage` — which together are the separation-of-duties split for payroll, so no
//! reviewer-who-cannot-pay role could exist — and `approval_finalize`.
//!
//! This asserts one direction only: every `Feature` has a row. The reverse (a catalog row with no
//! `Feature`) is deliberately not asserted. Thirteen such rows exist, and deleting one would break
//! the FK of any grant that already names it; a row no code reads is inert, whereas a missing row
//! removes capability. Only the second is worth failing a build over.

use sqlx::PgPool;

use console_platform_authz::Feature;

#[sqlx::test(migrator = "MIGRATOR")]
async fn every_feature_has_a_catalog_row(pool: PgPool) {
    let catalog: Vec<String> = sqlx::query_scalar("SELECT feature_key FROM feature_catalog")
        .fetch_all(&pool)
        .await
        .expect("read feature_catalog");

    let missing: Vec<&str> = Feature::ALL
        .iter()
        .map(|feature| feature.as_str())
        .filter(|key| !catalog.iter().any(|row| row == key))
        .collect();

    assert!(
        missing.is_empty(),
        "{} Feature(s) have no feature_catalog row and are therefore ungrantable through \
         policy_role_permissions, no matter what the compile-time matrix permits: {missing:?}",
        missing.len(),
    );
}

/// The catalog is not allowed to be empty or trivially small, which would make the assertion
/// above pass for the wrong reason if a migration ever truncated it.
#[sqlx::test(migrator = "MIGRATOR")]
async fn the_catalog_is_populated_rather_than_vacuously_satisfied(pool: PgPool) {
    let rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM feature_catalog")
        .fetch_one(&pool)
        .await
        .expect("count feature_catalog");

    assert!(
        rows >= Feature::ALL.len() as i64,
        "feature_catalog holds {rows} rows but there are {} Features; the coverage assertion \
         above would still pass on a truncated catalog only if Feature::ALL were also empty",
        Feature::ALL.len(),
    );
}

#[sqlx::test(migrations = false)]
async fn privacy_features_upgrade_preserves_existing_catalog_rows(pool: PgPool) {
    MIGRATOR.run_to(20261109010000000, &pool).await.unwrap();
    let file = Feature::PrivacyRequestFile.as_str();
    let decide = Feature::PrivacyRequestDecide.as_str();
    sqlx::query("INSERT INTO feature_catalog (feature_key) VALUES ($1)")
        .bind(file)
        .execute(&pool)
        .await
        .unwrap();
    let before: Vec<(String, time::OffsetDateTime)> =
        sqlx::query_as("SELECT feature_key, created_at FROM feature_catalog ORDER BY feature_key")
            .fetch_all(&pool)
            .await
            .unwrap();

    MIGRATOR.run(&pool).await.unwrap();

    let registered: Vec<String> = sqlx::query_scalar(
        "SELECT feature_key FROM feature_catalog WHERE feature_key = ANY($1) ORDER BY feature_key",
    )
    .bind([decide, file].as_slice())
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(registered, [decide, file]);
    let after: Vec<(String, time::OffsetDateTime)> = sqlx::query_as(
        "SELECT feature_key, created_at FROM feature_catalog WHERE feature_key = ANY($1) ORDER BY feature_key",
    )
    .bind(before.iter().map(|(key, _)| key.as_str()).collect::<Vec<_>>())
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(after, before);
}

#[sqlx::test(migrations = false)]
async fn overtime_catalog_upgrade_preserves_grants_and_allows_an_explicit_grant(pool: PgPool) {
    MIGRATOR.run_to(20261128063200000, &pool).await.unwrap();
    let org: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO organizations(id,slug,name) VALUES(gen_random_uuid(),'catalog-upgrade','Catalog') RETURNING id",
    ).fetch_one(&pool).await.unwrap();
    let role: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO policy_roles(org_id,role_key,display_name) VALUES($1,'attendance_reviewer','Attendance') RETURNING id",
    ).bind(org).fetch_one(&pool).await.unwrap();
    let grant = "INSERT INTO policy_role_permissions(org_id,role_id,feature_key,permission_level) VALUES($1,$2,$3,'allow')";
    let original = Feature::AttendanceExceptionManage.as_str();
    sqlx::query(grant)
        .bind(org)
        .bind(role)
        .bind(original)
        .execute(&pool)
        .await
        .unwrap();

    MIGRATOR.run(&pool).await.unwrap();

    let permissions: Vec<String> = sqlx::query_scalar(
        "SELECT feature_key FROM policy_role_permissions WHERE org_id=$1 AND role_id=$2",
    )
    .bind(org)
    .bind(role)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(permissions, [original]);
    let inserted = sqlx::query(grant)
        .bind(org)
        .bind(role)
        .bind(Feature::AttendanceOvertimeDecide.as_str())
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(inserted.rows_affected(), 1);
}

#[sqlx::test(migrations = false)]
async fn equipment_catalog_upgrade_preserves_existing_grants_across_tenants(pool: PgPool) {
    MIGRATOR.run_to(20261130032000000, &pool).await.unwrap();
    let read = Feature::EquipmentRegisterRead.as_str();
    let edit = Feature::EquipmentRegisterEdit.as_str();
    let import = Feature::EquipmentRegisterImport.as_str();
    let created: time::OffsetDateTime = sqlx::query_scalar(
        "INSERT INTO feature_catalog(feature_key) VALUES ($1) RETURNING created_at",
    )
    .bind(read)
    .fetch_one(&pool)
    .await
    .unwrap();

    for (slug, permission) in [
        ("equipment-policy-a", read),
        ("equipment-policy-b", Feature::Login.as_str()),
    ] {
        sqlx::query(
            "WITH tenant AS (
                 INSERT INTO organizations(id,slug,name) VALUES(gen_random_uuid(),$1,$1) RETURNING id
             ), role AS (
                 INSERT INTO policy_roles(org_id,role_key,display_name)
                 SELECT id,'operator','Operator' FROM tenant RETURNING org_id,id
             )
             INSERT INTO policy_role_permissions(org_id,role_id,feature_key,permission_level)
             SELECT org_id,id,$2,'limited' FROM role",
        ).bind(slug).bind(permission).execute(&pool).await.unwrap();
    }
    let grants = "SELECT jsonb_agg(p ORDER BY p.id) FROM policy_role_permissions p";
    let before: serde_json::Value = sqlx::query_scalar(grants).fetch_one(&pool).await.unwrap();
    MIGRATOR.run(&pool).await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    let replay = sqlx::raw_sql(include_str!(
        "../migrations/20261130040000000_equipment_register_feature_catalog.sql"
    ))
    .execute(&mut *tx)
    .await
    .unwrap();
    assert_eq!(replay.rows_affected(), 0);
    tx.commit().await.unwrap();
    let after: serde_json::Value = sqlx::query_scalar(grants).fetch_one(&pool).await.unwrap();
    assert_eq!(before, after);
    let preserved: time::OffsetDateTime =
        sqlx::query_scalar("SELECT created_at FROM feature_catalog WHERE feature_key=$1")
            .bind(read)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(created, preserved);
    let granted = sqlx::query(
        "INSERT INTO policy_role_permissions(org_id,role_id,feature_key,permission_level)
         SELECT org.id,r.id,k,'allow' FROM organizations org JOIN policy_roles r ON r.org_id=org.id
         CROSS JOIN unnest($1::text[]) AS k WHERE org.slug='equipment-policy-a' AND r.role_key='operator'",
    ).bind([edit, import].as_slice()).execute(&pool).await.unwrap();
    assert_eq!(granted.rows_affected(), 2);
}

/// One migrator for every `#[sqlx::test]` in this file (expanded once, not per test).
static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");
