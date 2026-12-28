// SPDX-License-Identifier: LicenseRef-Proprietary
//! An exit, an appointment or a salary account line names the people it is about: name, number and
//! place at the scope of that line alone. Everything else of their record stays shut, by address and
//! by search, and whoever has left is named only where the work goes on after the exit.
use super::*;

const NAMES: &str = "/api/v1/employees/names";

pub(super) async fn holding(w: &mut World, lines: &[(&str, &str, &str, Option<&str>)]) -> Ctx {
    let user = support::add_user(&w.pool, w.org, &[]).await;
    for (domain, level, kind, node) in lines {
        let role = w
            .role(
                &format!("{domain} {level} {}", Uuid::new_v4()),
                json!([{ "domain": domain, "levels": [level] }]),
            )
            .await;
        w.grant(user, &role, kind, *node).await;
    }
    support::ctx(&w.pool, w.org, user, &[], None).await
}

/// The ids and the total the names read answers.
async fn named(ctx: &Ctx, query: &str) -> (Vec<String>, i64) {
    let (status, page) = ctx.call("GET", &format!("{NAMES}{query}"), None).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    let mut ids: Vec<String> = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id"].as_str().unwrap().to_owned())
        .collect();
    ids.sort();
    (ids, page["total"].as_i64().unwrap())
}

fn sorted<const N: usize>(ids: [&String; N]) -> Vec<String> {
    let mut ids: Vec<String> = ids.into_iter().cloned().collect();
    ids.sort();
    ids
}

async fn report_exit(w: &World, person: &str) -> String {
    let body = json!({ "employee_id": person, "effective_exit_date": "2027-03-31",
                       "site_manager_note": "Leaving" });
    let made = w.ok("POST", "/api/v1/hr/exit-cases", body).await;
    made["id"].as_str().unwrap().to_owned()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_exit_line_names_the_people_at_its_own_scope_and_nothing_else_of_them(pool: PgPool) {
    let mut w = world::world(pool).await;
    let (_, _, neighbour) = w.sibling().await;
    let (wp_a, a1, a2, b1) = (w.wp_a.clone(), w.a1.clone(), w.a2.clone(), w.b1.clone());
    let (mine, other) = (report_exit(&w, &a1).await, report_exit(&w, &b1).await);
    // Another line over the whole company must not widen whom the exit line names.
    let site = holding(
        &mut w,
        &[
            ("exit", "edit", "WORKPLACE", Some(&wp_a)),
            ("attendance", "view", "TENANT", None),
        ],
    )
    .await;

    assert_eq!(named(&site, "").await, (sorted([&a1, &a2]), 2));
    assert_eq!(named(&site, "?search=A-001").await, (sorted([&a1]), 1));
    let (_, page) = site
        .call("GET", &format!("{NAMES}?employee_id={a1}"), None)
        .await;
    let person = page["items"][0].as_object().unwrap();
    assert_eq!(
        person.keys().map(String::as_str).collect::<Vec<_>>(),
        [
            "id",
            "name",
            "employee_number",
            "company",
            "worksite_name",
            "org_unit"
        ],
        "{page}"
    );
    // Outside the scope: not listed, not counted, not found by name, number or id; a phone finds nobody.
    for query in [
        "?search=B-001".to_owned(),
        "?search=A-901".to_owned(),
        "?search=010-1234".to_owned(),
        format!("?employee_id={b1}"),
        format!("?employee_id={neighbour}"),
    ] {
        assert_eq!(named(&site, &query).await, (vec![], 0), "{query}");
    }

    let export = "/api/v1/employees/export.csv?export_purpose=INTERNAL_REVIEW";
    let mut shut = vec![
        "/api/v1/employees".to_owned(),
        "/api/v1/employees?search=A-001".to_owned(),
        "/api/v1/employees/facets".to_owned(),
        export.to_owned(),
        "/api/v1/hr/org-chart".to_owned(),
        "/api/v1/hr/people/data-health".to_owned(),
        "/api/v1/hr/absence-exit-dashboard".to_owned(),
        "/api/v1/payroll/runs".to_owned(),
        format!("/api/v1/hr/certificates?employee_id={a1}"),
    ];
    for door in [
        "",
        "/lifecycle-events",
        "/personal-facts",
        "/register-facts",
        "/employment-facts",
        "/contracts",
        "/records",
        "/corrections",
        "/rrn",
        "/bank-account",
        "/employee-number/history",
    ] {
        shut.push(format!("/api/v1/employees/{a1}{door}"));
    }
    for uri in shut {
        let (status, body) = site.call("GET", &uri, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}: {body}");
        assert!(!body.to_string().contains("A-001"), "{uri}: {body}");
    }
    for field in ["PHONE", "BIRTH_DATE", "ADDRESS", "RRN"] {
        let body = json!({ "field": field, "reason_code": "IDENTITY_VERIFICATION" });
        let uri = format!("/api/v1/employees/{a1}/reveal");
        let (status, answer) = site.call("POST", &uri, Some(body)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{field}: {answer}");
    }

    // The cases of those people, in the list, its counts and one by one.
    let (status, list) = site.call("GET", "/api/v1/hr/exit-cases", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(
        (&list["total"], &list["items"][0]["id"]),
        (&json!(1), &json!(mine))
    );
    let (_, none) = site
        .call("GET", "/api/v1/hr/exit-cases?search=B-001", None)
        .await;
    assert_eq!(none["total"], 0, "{none}");
    let (_, counts) = site.call("GET", "/api/v1/hr/exit-cases/counts", None).await;
    assert_eq!(counts["all"], 1, "{counts}");
    for (case, expected) in [(mine, StatusCode::OK), (other, StatusCode::NOT_FOUND)] {
        let (status, body) = site
            .call("GET", &format!("/api/v1/hr/exit-cases/{case}"), None)
            .await;
        assert_eq!(status, expected, "{body}");
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn who_has_left_is_named_to_the_lines_whose_work_goes_on(pool: PgPool) {
    let mut w = world::world(pool).await;
    let (dept_x, a1, a2, b1) = (w.dept_x.clone(), w.a1.clone(), w.a2.clone(), w.b1.clone());
    let everyone = sorted([&a1, &a2, &b1]);
    let mut holders = Vec::new();
    for (domain, level) in [
        ("exit", "approve"),
        ("bank", "view"),
        ("appointment", "edit"),
    ] {
        holders.push(holding(&mut w, &[(domain, level, "TENANT", None)]).await);
    }
    let department = holding(&mut w, &[("exit", "edit", "DEPARTMENT", Some(&dept_x))]).await;
    // Neither reading appointments nor any line that is not about one person names anybody.
    let nobody = holding(
        &mut w,
        &[
            ("appointment", "view", "TENANT", None),
            ("attendance", "view", "TENANT", None),
            ("pay", "view", "TENANT", None),
        ],
    )
    .await;
    for holder in &holders {
        assert_eq!(named(holder, "").await, (everyone.clone(), 3));
    }
    assert_eq!(named(&department, "").await, (sorted([&a1]), 1));
    let (status, refused) = nobody.call("GET", NAMES, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    let mut tx = w.pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE employees SET employment_status = 'EXITED', exit_date = '2026-06-30' WHERE id = $1::uuid")
        .bind(&a1)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for (holder, expected) in holders
        .iter()
        .zip([&everyone, &everyone, &sorted([&a2, &b1])])
    {
        assert_eq!(&named(holder, "").await.0, expected);
    }
    assert_eq!(named(&department, "").await, (sorted([&a1]), 1));
}
