// SPDX-License-Identifier: LicenseRef-Proprietary
//! Which locks of pay groups stand beside one another over the same days.
use super::*;

/// A pay group's lock is refused beside its own and beside everyone's, and not beside another's.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_pay_groups_lock_is_refused_only_beside_one_that_covers_it(pool: PgPool) {
    let org = Uuid::new_v4();
    sqlx::query("INSERT INTO organizations (id, slug, name) VALUES ($1, $2, 'Lock Co')")
        .bind(org)
        .bind(format!("pl-{}", &org.simple().to_string()[..12]))
        .execute(&pool)
        .await
        .unwrap();
    let admin = seed_user(&pool, org, "SUPER_ADMIN").await;
    let keys = keys();
    let service = build_router(
        app_state(
            role_pool(&pool, "console_rt").await,
            role_pool(&pool, "console_leave_cmd").await,
            keys.1.clone(),
        )
        .unwrap(),
    );
    let token = token(&pool, &keys, org, admin, "SUPER_ADMIN").await;
    let company: Uuid = sqlx::query_scalar("INSERT INTO legal_entities (org_id,id,biz_kind,created_change_mode) VALUES ($1,gen_random_uuid(),'CORPORATION','MIGRATION') RETURNING id")
        .bind(org).fetch_one(&pool).await.unwrap();
    let mut groups = Vec::<Uuid>::new();
    for name in ["Monthly", "Daily"] {
        groups.push(sqlx::query_scalar("INSERT INTO pay_groups (org_id,id,legal_entity_id,name,pay_date_rule,base_period,variable_period,proration,channel,sensitive,pay_basis_allowed) VALUES ($1,gen_random_uuid(),$2,$3,'{\"day\":\"LAST_DAY\",\"month_offset\":0,\"non_business_day\":\"PREVIOUS\"}','{\"start_day\":\"FIRST\",\"month_offset\":0}','{\"start_day\":16,\"month_offset\":-1}','CALENDAR_DAYS','ATTESTATION_ONLY',false,ARRAY['MONTHLY']) RETURNING id")
            .bind(org).bind(company).bind(name).fetch_one(&pool).await.unwrap());
    }
    let (first, second) = (Some(groups[0]), Some(groups[1]));
    for (case, month, group, expected) in [
        ("the first", "2026-08", first, StatusCode::CREATED),
        ("beside its own", "2026-08", first, StatusCode::CONFLICT),
        ("beside another's", "2026-08", second, StatusCode::CREATED),
        (
            "everyone's beside both",
            "2026-08",
            None,
            StatusCode::CONFLICT,
        ),
        ("everyone's", "2026-10", None, StatusCode::CREATED),
        ("beside everyone's", "2026-10", first, StatusCode::CONFLICT),
    ] {
        let mut lock = json!({"domain": "payroll", "periodStart": format!("{month}-01"), "periodEnd": format!("{month}-28"), "reason": "Payroll close"});
        if let Some(group) = group {
            lock["payGroupId"] = json!(group);
        }
        let (status, body) = send(&service, "POST", LOCKS, &token, Some(lock)).await;
        assert_eq!(status, expected, "{case}: {body}");
    }
}
