// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

pub(super) async fn seed_branch(pool: &PgPool, org: OrgId, name: &str) -> BranchId {
    sqlx::query("INSERT INTO tenant_module_enrollments(org_id,module_key,enabled,change_ref) SELECT $1,'equipment',true,'equipment test' WHERE NOT EXISTS (SELECT 1 FROM tenant_module_enrollments WHERE org_id=$1 AND module_key='equipment')")
        .bind(org.as_uuid()).execute(pool).await.unwrap();
    let region: Uuid =
        sqlx::query_scalar("INSERT INTO regions (name, org_id) VALUES ($1,$2) RETURNING id")
            .bind(format!("region-{name}"))
            .bind(*org.as_uuid())
            .fetch_one(pool)
            .await
            .unwrap();
    BranchId::from_uuid(
        sqlx::query_scalar(
            "INSERT INTO branches (region_id,name,org_id) VALUES ($1,$2,$3) RETURNING id",
        )
        .bind(region)
        .bind(name)
        .bind(*org.as_uuid())
        .fetch_one(pool)
        .await
        .unwrap(),
    )
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn scoped_registers_filter_before_search_and_pagination(pool: PgPool) {
    let org = OrgId::one();
    let keys = Keys::generate();
    let runtime = runtime_role_pool(&pool).await;
    let visible = seed_branch(&pool, org, "visible-rental").await;
    let hidden = seed_branch(&pool, org, "hidden-rental").await;
    let user = seed_actor_with_grants(&pool, org, visible, &["equipment_3r_observe"]).await;
    let allowed = seed_dispatched_case(&pool, org, visible, user, "Visible").await;
    seed_dispatched_case(&pool, org, hidden, user, "Hidden").await;
    let token = keys
        .token(&pool, user, org, vec!["MEMBER".into()], vec![visible])
        .await;
    for path in [CASES, UNITS] {
        let (status, result) = send(
            &runtime,
            &keys,
            "GET",
            &format!("{path}?visible_only=true&limit=1"),
            &token,
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{result}");
        let rows = result.as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["branchId"], json!(visible.as_uuid()));
        if path == CASES {
            assert_eq!(rows[0]["id"], json!(allowed));
        }
        for filter in ["offset=1", "q=Hidden"] {
            let (status, page) = send(
                &runtime,
                &keys,
                "GET",
                &format!("{path}?visible_only=true&{filter}"),
                &token,
                None,
                None,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{page}");
            assert_eq!(page, json!([]));
        }
        assert_eq!(
            send(&runtime, &keys, "GET", path, &token, None, None)
                .await
                .0,
            StatusCode::FORBIDDEN
        );
    }
}
