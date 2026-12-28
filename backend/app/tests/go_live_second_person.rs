// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Starting operations can be given to a colleague: whoever holds the right over the whole company
//! reads the preview and starts with their own passkey. The service terms stay with the owner
//! account, and the colleague sees who that is while they are still open.
#[allow(dead_code)]
#[path = "../../test-support/org_change_fixtures.rs"]
mod grants;
#[path = "support/http.rs"]
mod support;

use console_kernel_core::OrgId;
use console_platform_test_support::soft_passkey::SoftKey;
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use support::{add_user, ctx, structure, tenant};

const PREVIEW: &str = "/api/v1/onboarding/go-live/preview";
const START: &str = "/api/v1/onboarding/go-live";
const TERMS: &str = "/api/v1/onboarding/terms";

fn blockers(preview: &Value) -> Vec<&str> {
    let items = preview["blockers"].as_array().unwrap();
    items.iter().map(|b| b["code"].as_str().unwrap()).collect()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_colleague_with_the_right_starts_operations_once_the_owner_accepted_the_terms(
    pool: PgPool,
) {
    let (org, owner) = tenant(&pool, &["SUPER_ADMIN"]).await;
    let owner_ctx = ctx(&pool, org, owner, &["SUPER_ADMIN"], None).await;
    let colleague = add_user(&pool, org, &[]).await;
    let web = ctx(&pool, org, colleague, &[], None).await;

    // Another right over the whole company does not open it.
    grants::grant_levels(&pool, colleague, "org", &["view", "edit", "approve"]).await;
    let (status, refused) = web.call("GET", PREVIEW, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(
        refused["error"]["reasons"],
        json!(["request_setup_permission"])
    );

    grants::grant_levels(&pool, colleague, "tenant", &["approve"]).await;
    let (status, preview) = web.call("GET", PREVIEW, None).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert!(
        blockers(&preview).contains(&"terms_not_accepted"),
        "{preview}"
    );
    assert_eq!(
        preview["owner_accounts"][0]["id"],
        json!(owner.as_uuid()),
        "{preview}"
    );
    assert_eq!(preview["owner_accounts"].as_array().unwrap().len(), 1);
    let (status, rail) = web.call("GET", "/api/v1/onboarding/checklist", None).await;
    assert_eq!(status, StatusCode::OK, "{rail}");
    let steps = rail["steps"].as_array().unwrap();
    let step = steps.iter().find(|s| s["key"] == "golive").unwrap();
    assert_eq!(step["can_act"], true, "{step}");

    // The terms bind the customer: a delegated right never accepts them.
    let (_, terms) = owner_ctx.call("GET", TERMS, None).await;
    let accept = json!({ "version": terms["version"], "sha256": terms["sha256"] });
    let (status, refused) = web.call("POST", TERMS, Some(accept)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(refused["error"]["reasons"], json!(["tenant_ops_required"]));

    // `structure` accepts the terms as the owner account.
    structure(&owner_ctx).await;
    let mut key = SoftKey::enroll(&pool, OrgId::from_uuid(org), colleague).await;
    let (_, preview) = web.call("GET", PREVIEW, None).await;
    assert_eq!(blockers(&preview), Vec::<&str>::new(), "{preview}");
    let mut start = json!({ "digest": preview["digest"] });
    let (status, _) = web.call("POST", START, Some(start.clone())).await;
    assert_eq!(status, StatusCode::PRECONDITION_REQUIRED);
    start["step_up"] = key.step_up(&pool).await;
    let (status, done) = web.call("POST", START, Some(start)).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(done["phase"], "OPERATING");
}

/// The right counts over the whole company only: one legal entity's holder starts nothing.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_right_over_one_legal_entity_does_not_start_the_company(pool: PgPool) {
    let (org, owner) = tenant(&pool, &["SUPER_ADMIN"]).await;
    let owner_ctx = ctx(&pool, org, owner, &["SUPER_ADMIN"], None).await;
    let (entity, ..) = structure(&owner_ctx).await;
    let (holder, colleague) = (
        add_user(&pool, org, &[]).await,
        add_user(&pool, org, &[]).await,
    );
    grants::grant_levels(&pool, holder, "tenant", &["approve"]).await;
    // rls-arming: ok test fixture copies the grant at one legal entity as owner; the API refuses such a grant.
    sqlx::query(
        "INSERT INTO access_grants(org_id,account_id,role_id,scope_kind,legal_entity_id,valid_from,effective_in_setup,change_mode,reason_code,granted_by) \
         SELECT org_id,$2,role_id,'LEGAL_ENTITY',$3::uuid,valid_from,effective_in_setup,change_mode,reason_code,granted_by \
         FROM access_grants WHERE account_id = $1",
    )
    .bind(holder.as_uuid())
    .bind(colleague.as_uuid())
    .bind(entity)
    .execute(&pool)
    .await
    .unwrap();
    let web = ctx(&pool, org, colleague, &[], None).await;
    let (status, refused) = web.call("GET", PREVIEW, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
}

/// Somebody who leads one department has a right: the preview does not list them with those who have none.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_right_over_one_department_is_not_reported_as_no_right(pool: PgPool) {
    let (org, owner) = tenant(&pool, &["SUPER_ADMIN"]).await;
    let owner_ctx = ctx(&pool, org, owner, &["SUPER_ADMIN"], None).await;
    let (_, _, _, unit) = structure(&owner_ctx).await;
    let leader = add_user(&pool, org, &[]).await;
    let nobody = add_user(&pool, org, &[]).await;
    let holder = add_user(&pool, org, &[]).await;
    grants::grant_levels(&pool, holder, "hr_basic", &["view"]).await;
    // rls-arming: ok test fixture copies the grant at one department as owner.
    sqlx::query(
        "INSERT INTO access_grants(org_id,account_id,role_id,scope_kind,org_unit_id,valid_from,effective_in_setup,change_mode,reason_code,granted_by) \
         SELECT org_id,$2,role_id,'DEPARTMENT',$3::uuid,valid_from,effective_in_setup,change_mode,reason_code,granted_by \
         FROM access_grants WHERE account_id = $1",
    )
    .bind(holder.as_uuid())
    .bind(leader.as_uuid())
    .bind(unit)
    .execute(&pool)
    .await
    .unwrap();
    let (status, preview) = owner_ctx.call("GET", PREVIEW, None).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    let without: Vec<&str> = (preview["hr_accounts_with_no_grant"]
        .as_array()
        .unwrap()
        .iter())
    .map(|account| account["id"].as_str().unwrap())
    .collect();
    assert_eq!(without, [nobody.to_string()], "{preview}");
}
