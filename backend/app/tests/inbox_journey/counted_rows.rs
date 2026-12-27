// SPDX-License-Identifier: LicenseRef-Proprietary
//! What one row for everybody may hide, and whom its link shows.

use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn putting_one_person_off_does_not_hide_the_people_who_join_them(pool: PgPool) {
    let (org, user) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    let ctx = http::ctx(&pool, org, user, &["SUPER_ADMIN"], None).await;
    let first = followup_person(&pool, org, "first").await;
    let until = (time::OffsetDateTime::now_utc().date() + Duration::days(7)).to_string();
    for namespace in ["hr_register", "hr_unplaced"] {
        let path = format!("{INBOX}/items/{namespace}:{first}/snooze");
        let (status, body) = ctx
            .call("POST", &path, Some(json!({ "until": until })))
            .await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    }
    let page = inbox(&ctx).await;
    assert!(items_of(&page, "register_review").is_empty(), "{page}");

    followup_person(&pool, org, "later").await;
    let page = inbox(&ctx).await;
    for (kind, namespace) in [
        ("register_review", "hr_register"),
        ("unplaced", "hr_unplaced"),
    ] {
        let rows = items_of(&page, kind);
        assert_eq!(rows.len(), 1, "{page}");
        assert_eq!(rows[0]["title"], "2", "{page}");
        assert_eq!(rows[0]["id"], format!("{namespace}:{org}"), "{page}");
    }

    // The row for everybody is put off as itself.
    let path = format!("{INBOX}/items/hr_register:{org}/snooze");
    let (status, body) = ctx
        .call("POST", &path, Some(json!({ "until": until })))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    let page = inbox(&ctx).await;
    assert!(items_of(&page, "register_review").is_empty(), "{page}");
    assert_eq!(items_of(&page, "unplaced").len(), 1, "{page}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_reader_shown_a_counted_row_may_open_the_list_it_links(pool: PgPool) {
    let (org, user) = http::tenant(&pool, &["EXECUTIVE"]).await;
    let ctx = http::ctx(&pool, org, user, &["EXECUTIVE"], None).await;
    let mut people = BTreeSet::new();
    for name in ["one", "two"] {
        people.insert(followup_person(&pool, org, name).await.to_string());
    }
    let page = inbox(&ctx).await;
    let rows = items_of(&page, "unplaced");
    assert_eq!(rows[0]["links"][0]["kind"], "people_review", "{page}");
    // The roster list the row opens, as the web asks for it.
    let (status, list) = ctx
        .call(
            "GET",
            "/api/v1/employees?home_branch_review_required=true&status=ACTIVE,ON_LEAVE,UNKNOWN,PRE_HIRE",
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let listed: BTreeSet<_> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(listed, people, "{list}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_leavers_missing_details_are_counted_and_listed_alike(pool: PgPool) {
    let (org, user) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    let ctx = http::ctx(&pool, org, user, &["SUPER_ADMIN"], None).await;
    followup_person(&pool, org, "present").await;
    let leaver = followup_person(&pool, org, "left").await;
    sqlx::query("UPDATE employees SET employment_status='EXITED',exit_date=(entity_today()-30)::text WHERE id=$1")
        .bind(leaver).execute(&pool).await.unwrap();
    let page = inbox(&ctx).await;
    assert_eq!(
        items_of(&page, "register_review")[0]["title"],
        "2",
        "{page}"
    );
    // Every status, as the row's link asks for it.
    let (status, list) = ctx
        .call(
            "GET",
            "/api/v1/employees?register_review_required=true",
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["items"].as_array().unwrap().len(), 2, "{list}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn every_page_names_the_count_of_the_whole_list(pool: PgPool) {
    let (org, user) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    let ctx = http::ctx(&pool, org, user, &["SUPER_ADMIN"], None).await;
    for name in ["one", "two", "three", "four", "five"] {
        let employee = followup_person(&pool, org, name).await;
        sqlx::query("UPDATE employees SET identity_review_required=true WHERE id=$1")
            .bind(employee)
            .execute(&pool)
            .await
            .unwrap();
    }
    let whole = inbox(&ctx).await;
    assert_eq!(items_of(&whole, "identity_review").len(), 5, "{whole}");
    let (mut walked, mut cursor) = (BTreeSet::new(), String::new());
    loop {
        let (status, page) = ctx
            .call("GET", &format!("{INBOX}?limit=2{cursor}"), None)
            .await;
        assert_eq!(status, StatusCode::OK, "{page}");
        assert_eq!(page["total"], whole["total"], "{page}");
        for (kind, people) in [("identity_review", 5), ("unplaced", 5)] {
            for row in items_of(&page, kind) {
                assert_eq!(row["context"]["review_count"], people, "{page}");
                assert!(walked.insert(row["id"].to_string()), "{page}");
            }
        }
        let Some(next) = page["next_cursor"].as_str() else {
            break;
        };
        cursor = format!("&cursor={next}");
    }
    assert_eq!(
        walked.len(),
        6,
        "five people to check and one row for the unplaced"
    );
}
