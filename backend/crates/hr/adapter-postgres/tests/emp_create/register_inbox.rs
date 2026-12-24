use console_kernel_core::BranchScope;
use console_platform_authz::access::{NodeKind, ScopeGrant};
use console_platform_authz::{Feature, Principal};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use super::fixture::fixture;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn followups_share_directory_scope_and_name_the_longest_waiting(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    let mut body = f.body("inside", "REGULAR");
    body.name = "김범위".into();
    let inside = f.create(body).await.unwrap().employee;
    for (name, key) in [("김외부", "outside"), ("김마지막", "last")] {
        let body = serde_json::from_value(serde_json::json!({
            "name": name, "hire_date": "2026-09-01", "idempotency_key": key
        }))
        .unwrap();
        f.create(body).await.unwrap();
    }
    let as_of: OffsetDateTime = sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(&pool)
        .await
        .unwrap();
    let scoped = |feature, unit| {
        Principal::new(
            f.principal.user_id,
            f.principal.org_id,
            Default::default(),
            BranchScope::All,
        )
        .with_scope_grants(vec![ScopeGrant {
            feature,
            kind: NodeKind::Department,
            id: unit,
        }])
    };
    let group =
        f.hr.register_review_group(&scoped(Feature::EmployeeDirectoryManage, f.unit), as_of)
            .await
            .unwrap()
            .unwrap();
    assert_eq!(group.total, 1);
    assert_eq!(group.first.0, inside.id);
    for principal in [
        scoped(Feature::EmployeeDirectoryManage, Uuid::new_v4()),
        scoped(Feature::EmployeeDirectoryRead, f.unit),
    ] {
        let group = f.hr.register_review_group(&principal, as_of).await.unwrap();
        assert!(group.is_none(), "a denied scope exposes no name or count");
    }
    let everyone =
        f.hr.register_review_group(&f.principal, as_of)
            .await
            .unwrap()
            .unwrap();
    assert_eq!(everyone.total, 3);
    assert_eq!(
        everyone.first.0, inside.id,
        "the first registered waits longest"
    );
}
