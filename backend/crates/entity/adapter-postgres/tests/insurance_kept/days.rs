// SPDX-License-Identifier: LicenseRef-Proprietary
// Changes dated later or earlier than the row in force, and changes of two people.

/// Rates and numbers are entered ahead, and corrected back: neither closes the insurance to the next change.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_change_dated_earlier_leaves_the_next_one_open(owner: PgPool) {
    let (w, _) = joint_site(owner).await;
    let number = |n: &str| json!([{ "insurer": "NPS", "mgmt_no": n }]);
    w.change("2026-06-01", number("12345678902")).await.unwrap();
    w.change("2026-03-02", number("12345678903")).await.unwrap();
    w.change("2026-06-01", number("12345678904")).await.unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_change_planned_for_later_leaves_the_next_one_open(owner: PgPool) {
    let (w, _) = joint_site(owner).await;
    let number = |n: &str| json!([{ "insurer": "NPS", "mgmt_no": n }]);
    w.change("2099-01-01", number("12345678904")).await.unwrap();
    w.change("2098-01-01", number("12345678905")).await.unwrap();
    w.change("2026-06-01", number("12345678906")).await.unwrap();

    // The page is given today's row of each insurer, and what is planned after it.
    let read = w.read().await;
    let rows = |list: &str| -> Vec<(String, String, String)> {
        let text = |v: &Value| v.as_str().unwrap().to_owned();
        let row = |r: &Value| {
            (
                text(&r["insurer"]),
                text(&r["effective_from"]),
                text(&r["mgmt_no"]["value"]),
            )
        };
        read[list].as_array().unwrap().iter().map(row).collect()
    };
    let row = |insurer: &str, on: &str, number: &str| {
        (insurer.to_owned(), on.to_owned(), number.to_owned())
    };
    assert_eq!(
        rows("insurance"),
        [
            row("EI", "2026-01-05", "12345678901"),
            row("IACI", "2026-01-05", "12345678901"),
            row("NHIS", "2026-01-05", "12345678901"),
            row("NPS", "2026-06-01", "12345678906"),
        ]
    );
    assert_eq!(
        rows("insurance_scheduled"),
        [
            row("NPS", "2098-01-01", "12345678905"),
            row("NPS", "2099-01-01", "12345678904"),
        ]
    );
}

/// The page is on today's row; the day chosen decides which row the change is laid over.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_change_is_laid_over_the_row_in_force_on_its_day(owner: PgPool) {
    let (w, _) = joint_site(owner).await;
    // Entered without numbers first; the number came a day before the correction reaches back.
    let bare = |insurer: &str| json!([{ "insurer": insurer, "status": "ESTABLISHED_NUMBER_PENDING", "established_on": null }]);
    let whole = |insurer: &str, n: &str| json!([{ "insurer": insurer, "status": "ESTABLISHED", "mgmt_no": n, "established_on": "2020-03-02" }]);
    w.change("2026-02-02", bare("NPS")).await.unwrap();
    w.change("2026-02-05", whole("NPS", "12345678902"))
        .await
        .unwrap();
    let cut = json!([{ "insurer": "NPS", "status": "ESTABLISHED", "mgmt_no": "12345678903" }]);
    let refused = w.change("2026-02-04", cut).await.unwrap_err();
    assert_eq!(
        refused,
        [("insurers[0].established_on".to_owned(), "required")]
    );
    w.change("2026-02-04", whole("NPS", "12345678903"))
        .await
        .unwrap();
    assert_eq!(w.row("NPS").await["mgmt_no"], json!("12345678903"));

    // The number is planned; the branch office added for that day leaves it.
    w.change("2026-02-02", bare("NHIS")).await.unwrap();
    w.change("2099-01-01", whole("NHIS", "12345678904"))
        .await
        .unwrap();
    let planned = w.row("NHIS").await;
    let office = json!({ "nhis_branch_office_code": "0202" });
    w.change(
        "2099-01-01",
        json!([with(&json!({ "insurer": "NHIS" }), office.clone())]),
    )
    .await
    .unwrap();
    assert_eq!(w.row("NHIS").await, with(&planned, office));
}

/// Each insurer has fewer changes than the workplace: a change of the one changed least counts too.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_change_somebody_else_made_meanwhile_is_never_written_over(owner: PgPool) {
    let (w, _) = joint_site(owner).await;
    let number = |insurer: &str, n: &str| json!([{ "insurer": insurer, "mgmt_no": n }]);
    w.change("2026-02-02", number("NPS", "12345678902"))
        .await
        .unwrap();
    let read = w.read().await["insurance_version"].clone();
    w.change("2026-02-02", number("NHIS", "12345678903"))
        .await
        .unwrap();
    let mine = number("NHIS", "12345678904");
    let refused = w.change_after(read, "2026-02-02", mine).await.unwrap_err();
    assert_eq!(refused.0, "stale_revision");
    assert_eq!(w.row("NHIS").await["mgmt_no"], json!("12345678903"));
}
