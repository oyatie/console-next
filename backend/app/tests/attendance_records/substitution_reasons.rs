// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

/// The form offers these five, so each must reach the register, and no other code may get as far as
/// the table, whose refusal is a server error.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_substitute_is_assigned_for_each_reason_and_for_no_other(pool: PgPool) {
    let (admin, people) = world(&pool).await;
    let branch: Uuid = sqlx::query_scalar("SELECT home_branch_id FROM employees WHERE id=$1")
        .bind(Uuid::parse_str(&people[0]).unwrap())
        .fetch_one(&pool)
        .await
        .unwrap();
    let day = OffsetDateTime::now_utc().date() + time::Duration::days(7);
    let body = |from: i32, reason: &str, detail: Option<&str>| {
        json!({
            "site": "Main", "role": "Guard", "branch_id": branch, "cover_date": day.to_string(),
            "from_minutes": from, "to_minutes": from + 60, "covered_employee_id": people[0],
            "reason_kind": reason, "reason_detail": detail, "worker_employee_id": people[1]
        })
    };
    let path = "/api/v1/attendance/substitutions";
    for (hour, reason, detail) in [
        (9, "NO_SHOW", None),
        (10, "APPROVED_LEAVE", None),
        (11, "HALF_DAY", None),
        (12, "LONG_TERM", None),
        (13, "OTHER", Some("Training")),
    ] {
        let (status, assigned) = admin
            .call("POST", path, Some(body(hour * 60, reason, detail)))
            .await;
        assert_eq!(status, StatusCode::CREATED, "{reason}: {assigned}");
        assert_eq!(assigned["reason_kind"], reason);
        assert_eq!(assigned["reason_detail"], json!(detail));
    }
    let (status, refused) = admin
        .call("POST", path, Some(body(14 * 60, "LEAVE", None)))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["error"]["code"], "validation");
    let filed: i64 = sqlx::query_scalar("SELECT count(*) FROM attendance_substitutions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(filed, 5);
}
