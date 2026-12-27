// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_reader_whose_company_was_erased_stays_on_the_record(pool: PgPool) {
    let harness = Harness::new(pool.clone()).await;
    let (org, sister) = (OrgId::one(), OrgId::new());
    seed_org(&pool, sister, "access-log-sister").await;
    let subject = seed_user(&pool, org, "Subject").await;
    let colleague = seed_user(&pool, org, "Colleague").await;
    let outsider = seed_user(&pool, sister, "Group administrator").await;
    let at = OffsetDateTime::now_utc() - Duration::minutes(5);
    for (reader, second) in [(colleague, 0), (outsider, 1)] {
        let facts = json!({ "subject_ids": [subject], "self_read": false });
        let target = ("user", &*subject.to_string());
        let at = at + Duration::seconds(second);
        record_access_audit(&pool, org, reader, "account.read", target, at, facts).await;
    }
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(outsider.as_uuid())
        .execute(&pool)
        .await
        .unwrap();

    let token = harness.token(org, subject, false).await;
    let (status, page) = get(&harness, "/api/v1/me/access-log", Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    let readers: Vec<_> = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["actor_name"].as_str().unwrap(),
                item["actor_erased"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(readers, [("", true), ("Colleague", false)]);
}
