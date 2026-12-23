// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]
//! `lines_calculation` totals and counts exactly the lines the list and `lines_total`
//! describe, for every filter and every kind of reader. `calculation` ignores the filters.
#[path = "support/toggled_harness.rs"]
mod harness;
#[path = "fixtures/pay_view.rs"]
mod pay_view;
#[path = "fixtures/run_of_five.rs"]
mod run_of_five;

use harness::{Harness, call};
use http::StatusCode;
use run_of_five::run_of_five;
use serde_json::{Value, json};
use sqlx::PgPool;

/// What the lines on the page add up to, in the shape the server must answer.
fn described_by(lines: &[Value]) -> Value {
    let calculated = lines
        .iter()
        .filter(|line| !line["net_won"].is_null())
        .count();
    let whole = !lines.is_empty() && calculated == lines.len();
    let sum = |field: &str| {
        whole.then(|| {
            lines
                .iter()
                .map(|line| line[field].as_i64().unwrap())
                .sum::<i64>()
        })
    };
    json!({
        "calculated_lines": calculated,
        "blocked_lines": lines.len() - calculated,
        "total_gross_won": sum("gross_won"),
        "total_deductions_won": sum("total_deductions_won"),
        "total_net_won": sum("net_won"),
    })
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_filtered_total_count_and_list_describe_the_same_people(pool: PgPool) {
    let h = Harness::new(pool, "register-filters").await;
    let owner = h.user("owner").await;
    let (run, at) = run_of_five(&h, owner).await;
    let app = h.app(&[]).await;
    let ([near, far], [team, _]) = (at.sites, at.units);

    let mut readers = Vec::new();
    for (name, entity, narrowed) in [
        ("tenant", None, None),
        ("legal entity", Some(at.entity), None),
        (
            "workplace",
            None,
            Some("scope_kind='WORKPLACE',workplace_id=$2"),
        ),
        (
            "department",
            None,
            Some("scope_kind='DEPARTMENT',org_unit_id=$2"),
        ),
    ] {
        let user = h.user(name).await;
        let grant = pay_view::grant_view(&h.pool, h.org, user, entity).await;
        if let Some(scope) = narrowed {
            // rls-arming: ok owner narrows a fixture grant, which the app never edits in place.
            let mut tx = h.pool.begin().await.unwrap();
            sqlx::query("SET LOCAL session_replication_role = replica")
                .execute(tx.as_mut())
                .await
                .unwrap();
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "UPDATE access_grants SET {scope} WHERE id=$1"
            )))
            .bind(grant)
            .bind(if name == "workplace" { near } else { team })
            .execute(tx.as_mut())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }
        readers.push((name, h.token(user).await));
    }

    let everyone = [
        "Alpha One",
        "Alpha Two",
        "Beta One",
        "Beta Two",
        "Gamma One",
    ];
    let reach = |reader: &str| match reader {
        "tenant" => everyone.to_vec(),
        "legal entity" => everyone[..4].to_vec(),
        "workplace" => vec!["Alpha One", "Beta One", "Beta Two"],
        _ => vec!["Alpha One", "Beta One"],
    };
    let filters = [
        (String::new(), everyone.to_vec()),
        ("missing_bank_only=true".to_owned(), vec!["Beta Two"]),
        (
            "attention_only=true".to_owned(),
            vec!["Alpha Two", "Beta One", "Beta Two"],
        ),
        ("q=Alpha".to_owned(), vec!["Alpha One", "Alpha Two"]),
        ("q=nobody".to_owned(), vec![]),
        (
            format!("legal_entity_id={}", at.entity),
            everyone[..4].to_vec(),
        ),
        (
            format!("legal_entity_id={}", at.other_entity),
            vec!["Gamma One"],
        ),
        (
            format!("workplace_id={near}"),
            vec!["Alpha One", "Beta One", "Beta Two"],
        ),
        (format!("workplace_id={far}"), vec!["Alpha Two"]),
        (format!("workplace_id={near}&q=Alpha"), vec!["Alpha One"]),
        (
            format!("workplace_id={near}&attention_only=true"),
            vec!["Beta One", "Beta Two"],
        ),
    ];
    for (reader, token) in &readers {
        let page = async |query: String| {
            let path = format!("/api/v1/payroll/runs/{run}?{query}");
            let (status, body) = call(&app, token, "GET", &path, None).await;
            assert_eq!(status, StatusCode::OK, "{reader} {query}: {body}");
            body
        };
        let whole = page("limit=100".to_owned()).await["calculation"].clone();
        let reached = reach(reader);
        for (filter, kept) in &filters {
            let expected: Vec<&str> = kept
                .iter()
                .copied()
                .filter(|n| reached.contains(n))
                .collect();
            let body = page(format!("limit=100&{filter}")).await;
            let lines = body["lines"].as_array().unwrap();
            let names: Vec<&str> = lines
                .iter()
                .map(|line| line["employee_display_name"].as_str().unwrap())
                .collect();
            assert_eq!(names, expected, "{reader} {filter}");
            assert_eq!(body["lines_total"], expected.len(), "{reader} {filter}");
            assert_eq!(
                body["lines_calculation"],
                described_by(lines),
                "{reader} {filter}"
            );
            // Never the page's figures: one line a page, or a page past the end, totals the same people.
            for turn in ["limit=1", "limit=1&offset=99"] {
                let turned = page(format!("{turn}&{filter}")).await;
                assert_eq!(
                    turned["lines_total"], body["lines_total"],
                    "{reader} {turn} {filter}"
                );
                assert_eq!(
                    turned["lines_calculation"], body["lines_calculation"],
                    "{reader} {turn} {filter}"
                );
            }
            // What a decision reads is everyone the reader may see, whatever is filtered.
            assert_eq!(body["calculation"], whole, "{reader} {filter}");
            assert_eq!(whole["blocked_lines"], 1, "{reader}");
            assert_eq!(whole["calculated_lines"], reached.len() - 1, "{reader}");
        }
    }
}
