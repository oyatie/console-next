// SPDX-License-Identifier: LicenseRef-Proprietary
//! The staff list as it is on screen, taken out as a sheet: its columns, its order, its people.
//! In the words the console writes, the import reads it again, asks nothing and changes nobody.
//! People, companies and numbers are synthetic.

use console_hr_adapter_postgres::directory::read_export::ExportPurposeQuery;
use console_hr_domain::import::form::{form_option_word, korean_heading};
use futures::StreamExt;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::harness::synthetic_identity::synthetic_rrn;
use crate::harness::{Importer, importer};
use crate::own_row;
use crate::setup_org::dry;
use crate::unit_path::two_entities;

const SCREEN: &str = "name,employee_number,company,workplace,org_unit,position,position_kind,grade,employment_type,hire_date,employment_status";
const PATH: &str = "Sales Division > Sales 1";

type Rows = Vec<Vec<String>>;

async fn taken_out(
    i: &Importer,
    query: Value,
    columns: &str,
    layout: Option<&str>,
) -> Result<Rows, (u16, &'static str)> {
    let purpose = ExportPurposeQuery {
        export_purpose: Some("INTERNAL_REVIEW".into()),
        layout: layout.map(Into::into),
        columns: Some(columns.into()),
        ..Default::default()
    };
    let query = serde_json::from_value(query).unwrap();
    let (_, chunks) = (i.f.hr)
        .export_employees_csv(i.f.principal.clone(), query, purpose)
        .await
        .map_err(|e| (e.status.as_u16(), e.code))?;
    let body = chunks
        .map(Result::unwrap)
        .collect::<Vec<_>>()
        .await
        .concat();
    Ok(
        (body.trim_start_matches('\u{feff}').trim_end().split("\r\n"))
            .map(|line| line.split(',').map(str::to_owned).collect())
            .collect(),
    )
}

/// The rows as the console writes them: its headings, its words for the states.
fn as_written(rows: &Rows) -> Rows {
    let screen = include_str!("../../../../../../packages/i18n/src/catalogs/ko/enum.ts");
    let word = |kind: &str| {
        let (_, value) = screen
            .split_once(&format!("\"enum.jobTitleKind.{kind}\": \""))
            .unwrap();
        value.split_once('"').unwrap().0.to_owned()
    };
    let heading = |key: &String| match key.as_str() {
        "position_kind" => word("POSITION"),
        "grade" => word("GRADE"),
        key => korean_heading(key).unwrap().to_owned(),
    };
    let mut sheet = vec![rows[0].iter().map(heading).collect::<Vec<_>>()];
    for row in &rows[1..] {
        sheet.push(
            (rows[0].iter().zip(row))
                .map(|(key, value)| match key.as_str() {
                    "position_kind" => "Lead".to_owned(),
                    "grade" => "G3".to_owned(),
                    "employment_type" | "employment_status" => {
                        form_option_word(key, value).unwrap().to_owned()
                    }
                    _ => value.clone(),
                })
                .collect(),
        );
    }
    sheet
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_list_on_screen_loads_again_without_a_question(pool: PgPool) {
    let mut i = importer(pool.clone()).await;
    let entities = two_entities(&i).await;
    let (a, b) = (entities[0].0.as_str(), entities[1].0.as_str());
    let head =
        "name,rrn,employee_number,hire_date,company,workplace,org_unit,position,employment_type";
    let mut rows: Rows = vec![head.split(',').map(Into::into).collect()];
    for (n, company, unit, hired) in [
        ("0012", a, PATH, "2024-03-04"),
        ("0003", b, PATH, "2022-01-03"),
        ("0007", a, "", "2023-05-02"),
        ("0020", a, "Sales Division", "2099-01-01"),
    ] {
        let person = format!("Synthetic Person {n}");
        let rrn = synthetic_rrn(n);
        rows.push(
            [
                person.as_str(),
                &rrn,
                n,
                hired,
                company,
                "Head Office",
                unit,
                "Manager",
                "CONTRACT",
            ]
            .map(Into::into)
            .to_vec(),
        );
    }
    let (run, plan) = dry(&i, "first.xlsx", &rows).await;
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    // What the first file called the company and the workplace is not what the screen shows.
    sqlx::query("UPDATE employees SET company = 'Unknown', worksite_name = NULL WHERE org_id = $1")
        .bind(i.org())
        .execute(&pool)
        .await
        .unwrap();

    let list = json!({ "sort": "-hire_date" });
    let file = taken_out(&i, list.clone(), SCREEN, None).await.unwrap();
    assert_eq!(file[0].join(","), SCREEN);
    let line = |n: &str, company: &str, unit: &str, hired: &str, status: &str| {
        format!(
            "Synthetic Person {n},{n},{company},Head Office,{unit},Manager,,,CONTRACT,{hired},{status}"
        )
    };
    let expected = [
        line("0020", a, "Sales Division", "2099-01-01", "PRE_HIRE"),
        line("0012", a, PATH, "2024-03-04", "ACTIVE"),
        line("0007", a, "", "2023-05-02", "ACTIVE"),
        line("0003", b, PATH, "2022-01-03", "ACTIVE"),
    ];
    assert_eq!(
        file[1..].iter().map(|r| r.join(",")).collect::<Vec<_>>(),
        expected
    );

    // The same people in the same order as the list, and the same file on an explicit day.
    let page = (i.f.hr)
        .list_employees(i.f.principal.clone(), serde_json::from_value(list).unwrap())
        .await
        .unwrap();
    let listed: Vec<_> = page.items.iter().map(|e| e.name.clone()).collect();
    assert_eq!(
        listed,
        file[1..].iter().map(|r| r[0].clone()).collect::<Vec<_>>()
    );
    let today: String = sqlx::query_scalar("SELECT entity_today()::text")
        .fetch_one(&pool)
        .await
        .unwrap();
    let on_day = json!({ "sort": "-hire_date", "as_of": today });
    assert_eq!(taken_out(&i, on_day, SCREEN, None).await.unwrap(), file);

    // Whoever loads it stands in it too: an own line that changes nothing is nobody's question.
    let own = i.person("Synthetic Person 0012").await.0;
    own_row::link(&i, own).await;
    // The file as it is: the fixture must not put a registration number into it.
    i.add_identity = false;
    let (_, again) = dry(&i, "again.xlsx", &as_written(&file)).await;
    assert_eq!(again.review.count, 0, "{:?}", again.review.items);
    assert_eq!((again.unchanged_rows, again.candidate_rows), (4, 4));
    assert_eq!(own_row::line(&again, own), ("unchanged", Vec::new()));

    // The record says who was taken out and which columns.
    let logged: Value = sqlx::query_scalar(
        "SELECT after_snap FROM audit_events WHERE org_id = $1 AND action = 'employee.export' \
         ORDER BY occurred_at LIMIT 1",
    )
    .bind(i.org())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(logged["row_count"], 4, "{logged}");
    assert_eq!(
        logged["columns"],
        json!(SCREEN.split(',').collect::<Vec<_>>())
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_column_the_list_does_not_have_is_refused(pool: PgPool) {
    let i = importer(pool).await;
    for (columns, layout) in [
        ("name,rrn", None),
        ("name,name", None),
        ("name,", None),
        ("rf:1", None),
        ("name", Some("register")),
    ] {
        let refused = taken_out(&i, json!({}), columns, layout).await;
        assert_eq!(refused.unwrap_err(), (422, "validation"), "{columns}");
    }
}
