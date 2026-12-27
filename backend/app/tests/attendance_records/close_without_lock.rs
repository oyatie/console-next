// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

/// What the close list says of the workplace's own close of `month`.
async fn no_period_lock(admin: &Ctx, branch: Uuid, month: &str) -> Value {
    let path = format!("/api/v1/attendance/closes?month={month}&branch_id={branch}");
    let (status, board) = admin.call("GET", &path, None).await;
    assert_eq!(status, StatusCode::OK, "{board}");
    let items = board["items"].as_array().unwrap();
    let own = |item: &&Value| item["branch_scope"] == json!(branch);
    let own = items.iter().find(own).unwrap();
    assert!(
        own["close"]
            .get("period_lock_id")
            .is_none_or(Value::is_null)
    );
    own["no_period_lock"].clone()
}

/// A workplace's close has no lock of its own, whatever else locks the month: only the server can
/// say that nothing does.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_workplaces_close_says_that_no_period_lock_covers_its_month_only_when_none_does(
    pool: PgPool,
) {
    let (admin, people) = world(&pool).await;
    let branch: Uuid = sqlx::query_scalar("SELECT home_branch_id FROM employees WHERE id=$1")
        .bind(Uuid::parse_str(&people[0]).unwrap())
        .fetch_one(&pool)
        .await
        .unwrap();
    let close = "INSERT INTO attendance_month_closes(org_id,month,checks,attested_by,branch_id,period_lock_id) VALUES($1,$2::date,$4,$3,$5,$6)";
    let checks = json!({"open_exceptions":0,"pending_leave":0,"already_closed":false});
    for month in ["2026-09-01", "2026-10-01"] {
        sqlx::query(close)
            .bind(admin.org)
            .bind(month)
            .bind(admin.user.as_uuid())
            .bind(&checks)
            .bind(branch)
            .bind(None::<Uuid>)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(no_period_lock(&admin, branch, &month[..7]).await, true);
    }

    // Payroll locks its pay group's period, here the last half of September. Another company's is
    // neither the workplace's nor for its reader to learn of.
    let own: Uuid = sqlx::query_scalar("SELECT legal_entity_id FROM workplaces WHERE org_id=$1")
        .bind(admin.org)
        .fetch_one(&pool)
        .await
        .unwrap();
    let other: Uuid = sqlx::query_scalar("INSERT INTO legal_entities (org_id,id,biz_kind,created_change_mode) VALUES ($1,gen_random_uuid(),'CORPORATION','MIGRATION') RETURNING id")
        .bind(admin.org).fetch_one(&pool).await.unwrap();
    for (company, none_left) in [(other, true), (own, false)] {
        sqlx::query("WITH g AS (INSERT INTO pay_groups (org_id,id,legal_entity_id,name,pay_date_rule,base_period,variable_period,proration,channel,sensitive,pay_basis_allowed) SELECT $1,gen_random_uuid(),$3,'Monthly pay','{\"day\":\"LAST_DAY\",\"month_offset\":0,\"non_business_day\":\"PREVIOUS\"}','{\"start_day\":\"FIRST\",\"month_offset\":0}','{\"start_day\":16,\"month_offset\":-1}','CALENDAR_DAYS','ATTESTATION_ONLY',false,ARRAY['MONTHLY'] RETURNING org_id,id) INSERT INTO period_locks (org_id,domain,pay_group_id,period_start,period_end,reason,locked_by) SELECT org_id,'payroll',id,'2026-09-16','2026-09-30','payroll attendance close',$2 FROM g")
            .bind(admin.org).bind(admin.user.as_uuid()).bind(company).execute(&pool).await.unwrap();
        assert_eq!(no_period_lock(&admin, branch, "2026-09").await, none_left);
    }
    assert_eq!(no_period_lock(&admin, branch, "2026-10").await, true);

    // The company closes October too, with the lock of that close.
    let lock: Uuid = sqlx::query_scalar("INSERT INTO period_locks (org_id,domain,period_start,period_end,reason,locked_by) VALUES ($1,'payroll','2026-10-01','2026-10-31','attendance close 2026-10',$2) RETURNING id")
        .bind(admin.org).bind(admin.user.as_uuid()).fetch_one(&pool).await.unwrap();
    assert_eq!(no_period_lock(&admin, branch, "2026-10").await, false);

    // Unlocked, the month takes writes again: it is not a lock that is missing.
    sqlx::query("UPDATE period_locks SET unlocked_at=now(), unlocked_by=$2, unlock_reason='Late record', unlock_reason_code='RETRO_CORRECTION', relock_at=now()+interval '4 hours', unlock_step_up_assertion_id=gen_random_uuid(), unlock_review_required=true WHERE id=$1")
        .bind(lock).bind(admin.user.as_uuid()).execute(&pool).await.unwrap();
    assert_eq!(no_period_lock(&admin, branch, "2026-10").await, false);
}
