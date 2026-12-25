// SPDX-License-Identifier: LicenseRef-Proprietary
//! What the reader narrows and what is counted: a figure is always that of the rows it opens.
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn status_and_place_narrow_the_work_and_the_places_keep_their_own_counts(pool: PgPool) {
    let w = managed(&pool).await;
    let joining = employee(&pool, w.tenant.org, "Lee", "N-2", "PRE_HIRE").await;
    sql(
        &pool,
        "UPDATE employees SET hire_on = CURRENT_DATE + 30, hire_date = (CURRENT_DATE + 30)::text WHERE org_id = $1 AND id = $2",
        w.tenant.org,
        joining,
    )
    .await;
    let hr = &w.tenant.hr;
    let everyone = read(&w, hr, serde_json::json!({})).await;
    let account = |work: &DataHealthWork| {
        work.rows
            .iter()
            .find(|r| r.field == "bank_account_missing")
            .map(|r| r.employee_ids.clone())
            .unwrap_or_default()
    };
    assert_eq!(account(&everyone), [w.employee, joining]);
    assert_eq!(due(&everyone, "unplaced"), [(Step::Record, None)]);
    let here = read(&w, hr, serde_json::json!({ "workplace_id": w.site })).await;
    assert_eq!(account(&here), [w.employee]);
    assert_eq!(due(&here, "unplaced"), []);
    assert!(here.complete.contains(&"unplaced"));
    let elsewhere = read(
        &w,
        hr,
        serde_json::json!({ "legal_entity_id": Uuid::new_v4() }),
    )
    .await;
    assert!(elsewhere.rows.is_empty());
    assert!(
        elsewhere.complete.is_empty(),
        "where nobody works nothing is filled in"
    );
    let places = |work: &DataHealthWork| -> Vec<_> {
        work.places
            .iter()
            .map(|p| (p.legal_entity_id, p.workplace_id, p.people))
            .collect()
    };
    for work in [&everyone, &here, &elsewhere] {
        assert_eq!(
            places(work),
            [(None, None, 1), (Some(w.entity), Some(w.site), 1)],
            "everyone with a gap, dated or not, whichever place is chosen"
        );
    }
    let joiners = read(&w, hr, serde_json::json!({ "status": "PRE_HIRE" })).await;
    assert_eq!(account(&joiners), [joining]);
    assert_eq!(places(&joiners), [(None, None, 1)]);

    let one = read(&w, hr, serde_json::json!({ "employee_id": joining })).await;
    assert_eq!(account(&one), [joining]);
    assert!(one.rows.iter().all(|r| r.employee_ids == [joining]));
    let whole = rows(&everyone);
    for (step, field, due_on, _) in rows(&one) {
        let same = |row: &(Step, &str, Option<String>, i64)| {
            (row.0, row.1, &row.2) == (step, field, &due_on)
        };
        assert!(whole.iter().any(same), "{field} as in the whole list");
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_chosen_steps_narrow_the_rows_and_every_figure_but_their_own(pool: PgPool) {
    let w = managed(&pool).await;
    let hr = &w.tenant.hr;
    let all = read(&w, hr, serde_json::json!({})).await;
    assert!(all.dated.people > 0);
    let some = read(&w, hr, serde_json::json!({ "steps": "REGISTER,RECORD" })).await;
    assert!(
        some.rows
            .iter()
            .all(|r| [Step::Register, Step::Record].contains(&r.step))
    );
    assert_eq!((some.dated, some.undated), (tally(0, 0), all.undated));
    assert_eq!(some.steps, all.steps);
    let none = read(&w, hr, serde_json::json!({ "steps": "PAYDAY" })).await;
    assert_eq!((none.rows.len(), none.places.len()), (0, 0));
    let refused = hr
        .people_data_health(
            principal(w.tenant.org, w.user),
            serde_json::from_value(serde_json::json!({ "steps": "TOMORROW" })).unwrap(),
        )
        .await
        .unwrap_err();
    assert_eq!(refused.status.as_u16(), 422);
}

/// A long overdue list never crowds this week's rows out of the answer.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn each_window_serves_its_own_soonest_rows(pool: PgPool) {
    let w = managed(&pool).await;
    let (today, day) = (today_kst(), Duration::days(1));
    let mut paydays = Vec::new();
    for n in 0..103 {
        let who = employee(&pool, w.tenant.org, "Lee", &format!("N-{n}"), "ACTIVE").await;
        paydays.push(NextPayday {
            employee_id: who,
            pay_group: "Office".into(),
            month: today.replace_day(1).unwrap(),
            cutoff_on: None,
            pay_on: if n < 102 {
                today - day * (n + 1)
            } else {
                today + day * 2
            },
            has_wage: true,
        });
    }
    let hr = w
        .tenant
        .hr
        .clone()
        .with_next_paydays(Arc::new(Paydays(paydays)));
    let query = serde_json::from_value(serde_json::json!({ "steps": "PAYDAY" })).unwrap();
    let work = hr
        .people_data_health(principal(w.tenant.org, w.user), query)
        .await
        .unwrap()
        .work;
    let served = |window| work.rows.iter().filter(|r| r.window == window).count();
    assert_eq!(
        (work.overdue, served(Window::Overdue)),
        (tally(102, 102), 100)
    );
    assert_eq!((work.week, served(Window::Week)), (tally(1, 1), 1));
    assert_eq!(
        work.rows[0].due_in_days,
        Some(-102),
        "the longest overdue first"
    );
}
