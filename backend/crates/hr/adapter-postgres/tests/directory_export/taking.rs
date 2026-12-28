// SPDX-License-Identifier: LicenseRef-Proprietary
//! Several people take a file at once, and somebody takes only those they ticked.
use super::*;

/// The service has four connections: three downloads nobody reads yet hold one each, the log of
/// each needs the fourth for a moment.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn three_downloads_run_at_once_and_the_next_one_is_told_to_wait(pool: PgPool) {
    let t = tenant(&pool).await;
    // Far more than the pieces that wait for a reader.
    ten_thousand_and_one(&pool, t.org, &"n".repeat(90)).await;
    let hr_user = user(&pool, t.org, None).await;
    let download = || {
        let columns = ExportPurposeQuery {
            columns: Some("name,employee_number".into()),
            ..purpose(Some("INTERNAL_REVIEW"))
        };
        (t.hr).export_employees_csv(principal(t.org, hr_user), no_filters(), columns)
    };
    let (a, b, c) = tokio::join!(download(), download(), download());
    let mut open = vec![a.unwrap().1, b.unwrap().1, c.unwrap().1];

    let busy = download().await.err().expect("a fourth download ran");
    assert_eq!((busy.status.as_u16(), busy.code), (429, "export_busy"));
    let sheet = |section| {
        let (hr, given) = (principal(t.org, hr_user), Some("INTERNAL_REVIEW"));
        (t.hr).record_section_sheet(hr, section, None, None, given, FilePasskey::default())
    };
    let busy = sheet(Section::Language).await.unwrap_err();
    assert_eq!((busy.status.as_u16(), busy.code), (429, "export_busy"));
    // Who brings no passkey hears that, and takes nobody's place.
    let phones = ExportPurposeQuery {
        columns: Some("name,phone".into()),
        ..purpose(Some("INTERNAL_REVIEW"))
    };
    let phones = (t.hr).export_employees_csv(principal(t.org, hr_user), no_filters(), phones);
    assert_eq!(phones.await.unwrap_err().code, "step_up_required");
    let family = sheet(Section::Family).await.unwrap_err();
    assert_eq!(family.code, "step_up_required");
    // Everybody else is still answered meanwhile.
    let listed = t.hr.list_employees(principal(t.org, hr_user), no_filters());
    assert_eq!(listed.await.unwrap().total, 10_001);

    // Somebody closes the page: the place is free again.
    drop(open.pop());
    let next = loop {
        match download().await {
            Ok((_, chunks)) => break chunks,
            Err(busy) => assert_eq!(busy.code, "export_busy"),
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    open.push(next);
    let read = futures::future::join_all(open.into_iter().map(|chunks| async move {
        let sizes = chunks.map(|chunk| {
            let chunk = chunk.unwrap();
            (chunk.len(), chunk.matches("\r\n").count())
        });
        sizes.collect::<Vec<_>>().await
    }));
    for chunks in read.await {
        assert_eq!(chunks.iter().map(|c| c.1).sum::<usize>(), 1 + 10_001);
        // Rows leave as they come: no piece grows with the list.
        assert!(chunks.iter().all(|c| c.0 < 66_000), "{chunks:?}");
    }
}

/// The people ticked, or everybody but those ticked off; the record says which list it was and
/// what the file is called.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_ticked_people_leave_and_the_record_names_the_file_and_the_filter(pool: PgPool) {
    let t = tenant(&pool).await;
    let kim = employee(&pool, t.org, "Kim", "A-1", "ACTIVE").await;
    let lee = employee(&pool, t.org, "Lee", "A-2", "ACTIVE").await;
    employee(&pool, t.org, "Choi", "A-3", "ACTIVE").await;
    employee(&pool, t.org, "Gone", "A-4", "EXITED").await;
    let hr_user = user(&pool, t.org, None).await;
    let taken = |filter: serde_json::Value, excluded: Option<String>, name: &str| {
        let wanted = ExportPurposeQuery {
            columns: Some("employee_number".into()),
            exclude_ids: excluded,
            file_name: Some(name.to_owned()),
            ..purpose(Some("INTERNAL_REVIEW"))
        };
        let filter = query(filter);
        let hr = &t.hr;
        async move {
            let (_, chunks) = (hr
                .export_employees_csv(principal(t.org, hr_user), filter, wanted)
                .await)
                .map_err(|e| e.status.as_u16())?;
            let body = chunks
                .map(Result::unwrap)
                .collect::<Vec<_>>()
                .await
                .concat();
            let mut rows: Vec<_> = (body.trim_end().split("\r\n").skip(1))
                .map(str::to_owned)
                .collect();
            rows.sort();
            Ok::<_, u16>(rows)
        }
    };
    let ticked = json!({ "ids": format!("{kim},{lee}") });
    assert_eq!(
        taken(ticked, None, "Staff.xlsx").await.unwrap(),
        ["A-1", "A-2"]
    );
    let working = json!({ "status": "ACTIVE", "search": "A-" });
    let but_lee = taken(working.clone(), Some(lee.to_string()), "Staff.xlsx").await;
    assert_eq!(but_lee.unwrap(), ["A-1", "A-3"]);
    assert_eq!(taken(working, None, "../Staff.xlsx").await, Err(422));

    let rows = access_rows(&pool, t.org).await;
    assert_eq!(rows.len(), 2);
    let said = |n: usize| {
        (
            &rows[n].2["filter"],
            &rows[n].2["row_count"],
            &rows[n].2["file_name"],
        )
    };
    let (two, name) = (json!(2), json!("Staff.xlsx"));
    assert_eq!(said(0), (&json!({ "ids": 2 }), &two, &name));
    let filter = json!({ "status": "ACTIVE", "search": true, "excluded": 1 });
    assert_eq!(said(1), (&filter, &two, &name));
    assert!(
        rows[1].2.get("passkey_verified").is_none(),
        "nothing personal in it"
    );
    let logged: Vec<String> =
        sqlx::query_scalar("SELECT DISTINCT file_name FROM excel_export_logs WHERE org_id = $1")
            .bind(t.org)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(logged, ["Staff.xlsx"]);
}
