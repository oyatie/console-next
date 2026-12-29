// SPDX-License-Identifier: LicenseRef-Proprietary
//! The same rule as `own_row` for the roster facts and the values staged beside them.

use serde_json::json;
use sqlx::PgPool;

use crate::harness::importer;
use crate::own_row::link;
use crate::roster_sheet::{facts, run, staged};

/// A value that differs from the one on file and a staged one are left as well, and nothing staged outlives the apply.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_recorded_fact_and_a_staged_one_are_left_to_somebody_else(pool: PgPool) {
    let i = importer(pool).await;
    let (first, plan) = run(
        &i,
        &["F-1|Van Nguyen|2024-03-04|Vietnam|E-9||2024-03-04|||||||Van@Example.com||"],
    )
    .await;
    i.apply(first, &plan.dry_run_digest).await.unwrap();
    let own = i.person("Van Nguyen").await.0;
    link(&i, own).await;

    let (second, plan) = run(
        &i,
        &["F-1|Van Nguyen|2024-03-04|Vietnam|E-9||2025-01-01|||||||Own@Example.com||"],
    )
    .await;
    let row = serde_json::to_value(&plan.rows[0]).unwrap();
    assert_eq!(
        (&row["outcome"], &row["deferred"]),
        (
            &json!("unchanged"),
            &json!([{"field": "personal_email", "from": null, "to": null, "route": "own_record"},
                    {"field": "leave_base_date", "from": "2024-03-04", "to": "2025-01-01", "route": "own_record"}])
        ),
        "{row}"
    );
    i.apply(second, &plan.dry_run_digest).await.unwrap();
    let after = facts(&i, "F-1").await;
    assert_eq!(
        (&after["leave_base_date"], &after["personal_email"]),
        (&json!("2024-03-04"), &json!("Van@example.com"))
    );
    assert_eq!(staged(&i).await, 0);
}
