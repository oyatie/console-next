// SPDX-License-Identifier: LicenseRef-Proprietary
#[path = "../../../test-support/org_change_scope.rs"]
pub(super) mod local;
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_reviewer_can_act_only_on_the_document_offered_in_their_inbox(pool: PgPool) {
    let (org, maker, _) = fixtures::setup(&pool).await;
    sqlx::query("UPDATE users SET display_name='Outside drafter' WHERE id=$1")
        .bind(maker.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    let actor = http::add_user(&pool, org, &["MEMBER"]).await;
    people::bind_user_to_distinct_person(&pool, actor).await;
    grants::grant_org_approve(&pool, actor).await;
    let (inside, _) = local::department(&pool, org, maker).await;
    let (outside, _) = local::department(&pool, org, maker).await;
    local::narrow(&pool, maker, actor, inside, false).await;
    let own = fixtures::document(&pool, org, maker, "OC-2026-0001").await;
    let mixed = fixtures::document(&pool, org, maker, "OC-2026-0002").await;
    for (id, parent) in [(own, inside), (mixed, outside)] {
        sqlx::query("UPDATE org_change_requests SET target_kind='ORG_UNIT',target_ref=$2,proposal=$3 WHERE id=$1")
            .bind(id).bind(inside.to_string())
            .bind(json!([{"op":"CREATE_ORG_UNIT","kind":"DEPARTMENT","parentId":parent,"name":"Projects"}]))
            .execute(&pool).await.unwrap();
    }
    let ctx = fixtures::ctx(&pool, org, actor, &["MEMBER"], None).await;
    let uri = format!("/api/v1/approvals/org_change:{own}");
    let hidden = format!("/api/v1/approvals/org_change:{mixed}");
    for path in [
        "/api/v1/approvals?box=pending",
        "/api/v1/me/action-inbox?filter=turn",
    ] {
        let (status, page) = ctx.call("GET", path, None).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        assert!(!page.to_string().contains("Outside drafter"), "{page}");
        assert!(!page.to_string().contains(&maker.to_string()), "{page}");
        let ids: Vec<_> = page["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["id"].as_str())
            .filter(|id| id.starts_with("org_change:"))
            .collect();
        assert_eq!(ids, vec![format!("org_change:{own}")], "{page}");
    }
    let (status, doc) = ctx.call("GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{doc}");
    assert_eq!(doc["my_actions"]["kind"], "approve");
    assert_eq!(doc["requester"], json!({"id": Uuid::nil(),"name":""}));
    let admin = fixtures::ctx(&pool, org, maker, &["SUPER_ADMIN"], None).await;
    let (status, full) = admin.call("GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{full}");
    assert_eq!(full["requester"]["id"], maker.to_string());
    assert_eq!(full["fingerprint"], doc["fingerprint"]);
    assert_eq!(
        ctx.call("GET", &hidden, None).await.0,
        StatusCode::NOT_FOUND
    );
    let body = decision(&doc, "APPROVE", json!({}));
    let (status, refusal) = ctx
        .call("POST", &format!("{hidden}/decision"), Some(body.clone()))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{refusal}");
    assert_eq!(first_step(&pool, mixed).await.0, "PENDING");
    let (status, receipt) = ctx
        .call("POST", &format!("{uri}/decision"), Some(body))
        .await;
    assert_eq!(status, StatusCode::OK, "{receipt}");
    assert_eq!(first_step(&pool, own).await.0, "APPROVED");
}
