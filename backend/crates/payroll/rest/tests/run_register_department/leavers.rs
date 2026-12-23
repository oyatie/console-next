// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whoever left during the period is paid by it, so the department they left from still
//! reads their line, and only that department.
use serde_json::json;
use sqlx::PgPool;

use super::world::{names, world};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_leaver_stays_on_the_register_of_the_department_they_left_from(pool: PgPool) {
    let w = world(pool).await;
    let [first, second, elsewhere] = w.units;
    let (to_second, to_elsewhere) = (
        json!({"to_org_unit_id": second}),
        json!({"to_org_unit_id": elsewhere}),
    );
    w.hire("Stayed").await;
    let left = w.hire("Left").await;
    w.exit(left, "2026-11-15").await;
    let moved = w.hire("Moved then left").await;
    w.record(moved, "TRANSFER", "2026-11-10", to_second.clone())
        .await;
    w.exit(moved, "2026-11-20").await;
    // At the period end still in the first department; read now, they belong to neither
    // that department nor its site.
    let gone = w.hire("Moved site later, then left").await;
    w.record(gone, "TRANSFER", "2026-12-05", to_elsewhere).await;
    w.exit(gone, "2026-12-10").await;
    let sibling = w.hire("Moved team later, then left").await;
    w.record(sibling, "TRANSFER", "2026-12-05", to_second).await;
    w.exit(sibling, "2026-12-10").await;
    w.pay_november().await;

    let register = w.register(w.reader(first).await).await.unwrap();
    assert_eq!(names(&register), ["Left", "Stayed"]);
    assert_eq!(register["lines_total"], 2);
    assert_eq!(register["missing_bank_account_count"], 2);
    assert_eq!(register["calculation"]["calculated_lines"], 2);
    assert_eq!(register["calculation"]["total_net_won"], 5_400_000);
    let register = w.register(w.reader(second).await).await.unwrap();
    assert_eq!(names(&register), ["Moved then left"]);
    assert_eq!(register["lines_total"], 1);
    assert_eq!(register["calculation"]["total_net_won"], 2_700_000);
    assert!(w.register(w.reader(elsewhere).await).await.is_none());
}
