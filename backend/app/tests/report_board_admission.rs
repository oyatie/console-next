// SPDX-License-Identifier: LicenseRef-Proprietary
#![cfg(feature = "reporting-boards")]
#![allow(clippy::unwrap_used)]
#[path = "support/http.rs"]
mod http;
use ::http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

const KPI: &str = "/api/v1/kpi?period=2026-11-01..2026-12-01&scope=company";
const DIARY: &str = "/api/v1/reporting/work-diary?date=2026-11-01";
const CONFIRM: &str = "/api/v1/reporting/work-diary/confirm?date=2026-11-01";

async fn enrolled(pool: &PgPool, org: Uuid) {
    sqlx::query("INSERT INTO tenant_module_enrollments(org_id,module_key,enabled,change_ref) VALUES($1,'reporting',true,'report-test')")
        .bind(org).execute(pool).await.unwrap();
}

async fn capabilities(ctx: &http::Ctx) -> Value {
    let (status, caps) = ctx.call("GET", "/api/v1/me/authz", None).await;
    assert_eq!(status, StatusCode::OK, "{caps}");
    caps["capabilities"].clone()
}
fn serves(caps: &Value, name: &str) -> bool {
    caps.as_array()
        .unwrap()
        .iter()
        .any(|entry| entry["feature"] == name)
}
fn revision(path: &str, record: &Value) -> String {
    format!(
        "{path}&expected_updated_at={}",
        record["updated_at"].as_str().unwrap().replace('+', "%2B")
    )
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn tenant_diary_is_generated_once_edits_settle_and_stale_or_disabled_commands_fail(
    pool: PgPool,
) {
    let (org, admin) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    let ctx = http::ctx(&pool, org, admin, &["SUPER_ADMIN"], None).await;
    for route in [KPI, DIARY] {
        let (status, error) = ctx.call("GET", route, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{error}");
        assert_eq!(error["error"]["code"], "module_disabled");
    }
    let caps = capabilities(&ctx).await;
    assert!(!serves(&caps, "served_work_diary"));
    assert!(!serves(&caps, "served_reporting_kpi"));
    enrolled(&pool, org).await;
    let caps = capabilities(&ctx).await;
    assert!(serves(&caps, "served_work_diary"));
    assert!(serves(&caps, "served_reporting_kpi"));
    let (status, report) = ctx.call("GET", KPI, None).await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(report["requested_scope"]["kind"], "company");
    assert!(report["period"]["start"].is_string());
    let (first, second) = tokio::join!(ctx.call("GET", DIARY, None), ctx.call("GET", DIARY, None));
    let (status, original) = first;
    assert_eq!(status, StatusCode::OK, "{original}");
    assert_eq!(second, (StatusCode::OK, original.clone()));
    assert_eq!(original["date"], "2026-11-01");
    let notes = original["body"]["source_notes"].clone();
    let mut body = original["body"].clone();
    body["today_plans"] = json!("Handover at North");
    body["source_notes"] = json!([{"source_domain":"invented","reason":"invented"}]);
    let update = revision(DIARY, &original);
    let (status, saved) = ctx.call("PUT", &update, Some(json!({"body":body}))).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_ne!(saved["updated_at"], original["updated_at"]);
    assert_eq!(saved["body"]["source_notes"], notes);
    assert_eq!(saved["body"]["today_plans"], "Handover at North");
    assert_eq!(
        ctx.call("PUT", &update, Some(json!({"body":body}))).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        ctx.call("POST", &revision(CONFIRM, &original), None)
            .await
            .0,
        StatusCode::CONFLICT
    );
    let finish = revision(CONFIRM, &saved);
    let (status, done) = ctx.call("POST", &finish, None).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let intent = ctx.key.get();
    let (status, replay) = ctx.retry("POST", &finish, None).await;
    assert!(
        status == StatusCode::OK
            || (status == StatusCode::CONFLICT && replay["error"]["code"] == "command_applied"),
        "{status} {replay}"
    );
    assert_eq!(done["status"], "CONFIRMED");
    assert!(done["confirmed_at"].is_string());
    assert_eq!(
        ctx.call("PUT", &revision(DIARY, &done), Some(json!({"body":body})))
            .await
            .0,
        StatusCode::CONFLICT
    );
    let audits: Vec<(String, i64)> = sqlx::query_as(
        "SELECT action,count(*) FROM audit_events WHERE org_id=$1 AND action LIKE 'work_diary.%' GROUP BY action ORDER BY action",
    ).bind(org).fetch_all(&pool).await.unwrap();
    assert_eq!(
        audits,
        vec![
            ("work_diary.confirm".into(), 1),
            ("work_diary.generate".into(), 1),
            ("work_diary.update".into(), 1),
        ]
    );
    for enabled in [false, true] {
        sqlx::query("INSERT INTO tenant_setting_overrides(org_id,key,value,effective_from,set_by,reason_code) VALUES ($1,'module.reporting.enabled',$2,clock_timestamp(),$3,'POLICY_REVIEW')")
            .bind(org).bind(json!(enabled)).bind(admin.as_uuid()).execute(&pool).await.unwrap();
        let projection = capabilities(&ctx).await;
        assert_eq!(serves(&projection, "served_work_diary"), enabled);
        assert_eq!(serves(&projection, "served_reporting_kpi"), enabled);
        if !enabled {
            let (status, error) = ctx.send("POST", &finish, None, Some(intent)).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{error}");
            assert_eq!(error["error"]["code"], "module_disabled");
        }
    }
    let (other, admin) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    enrolled(&pool, other).await;
    let other_ctx = http::ctx(&pool, other, admin, &["SUPER_ADMIN"], None).await;
    let (status, other_row) = other_ctx.call("GET", DIARY, None).await;
    assert_eq!(status, StatusCode::OK, "{other_row}");
    assert_ne!(other_row["id"], original["id"]);
    assert_eq!(other_row["status"], "DRAFT");
    sqlx::query("UPDATE tenant_module_enrollments SET enabled=false WHERE org_id=$1 AND module_key='reporting'")
        .bind(org).execute(&pool).await.unwrap();
    let (status, error) = ctx.send("POST", &finish, None, Some(intent)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{error}");
    assert_eq!(error["error"]["code"], "module_disabled");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn explicit_branch_and_independent_role_grants_match_navigation(pool: PgPool) {
    let (org, owner) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    enrolled(&pool, org).await;
    let own: Uuid=sqlx::query_scalar("WITH r AS (INSERT INTO regions(org_id,name) VALUES($1,'Local') RETURNING id) INSERT INTO branches(org_id,region_id,name) SELECT $1,id,'North' FROM r RETURNING id")
        .bind(org).fetch_one(&pool).await.unwrap();
    for (name, kpi, diary) in [("kpi", true, false), ("diary", false, true)] {
        let user = http::add_user(&pool, org, &["MEMBER"]).await;
        let role:Uuid=sqlx::query_scalar("INSERT INTO policy_roles(org_id,role_key,display_name,status,is_system,created_by,updated_by) VALUES($1,$2,$2,'ACTIVE',false,$3,$3) RETURNING id")
            .bind(org).bind(name).bind(owner.as_uuid()).fetch_one(&pool).await.unwrap();
        for (feature, allowed) in [("kpi_read", kpi), ("daily_plan_review", diary)] {
            sqlx::query("INSERT INTO policy_role_permissions(org_id,role_id,feature_key,permission_level) VALUES($1,$2,$3,$4)")
                .bind(org).bind(role).bind(feature).bind(if allowed {"allow"} else {"deny"}).execute(&pool).await.unwrap();
        }
        sqlx::query("INSERT INTO user_role_assignments(org_id,user_id,role_id) VALUES($1,$2,$3)")
            .bind(org)
            .bind(user.as_uuid())
            .bind(role)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO user_branches(org_id,user_id,branch_id) VALUES($1,$2,$3)")
            .bind(org)
            .bind(user.as_uuid())
            .bind(own)
            .execute(&pool)
            .await
            .unwrap();
        let ctx = http::ctx(&pool, org, user, &["MEMBER"], None).await;
        let caps = capabilities(&ctx).await;
        for (cap, route, allowed) in [
            ("served_reporting_kpi", KPI, kpi),
            ("served_work_diary", DIARY, diary),
        ] {
            assert_eq!(serves(&caps, cap), allowed, "{caps}");
            let (status, data) = ctx.call("GET", route, None).await;
            assert_eq!(
                status,
                if allowed {
                    StatusCode::OK
                } else {
                    StatusCode::FORBIDDEN
                },
                "{data}"
            );
            if allowed {
                let grant = caps
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|c| c["feature"] == cap)
                    .unwrap();
                assert_eq!(grant["org_wide"], false);
            }
        }
        let outside = KPI.replace("company", &format!("branch:{}", Uuid::new_v4()));
        assert_eq!(
            ctx.call("GET", &outside, None).await.0,
            StatusCode::FORBIDDEN
        );
    }
}
