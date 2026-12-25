// SPDX-License-Identifier: LicenseRef-Proprietary
//! Somebody who may close a department but not manage the access on it proposes what becomes
//! of that access; whoever manages it decides, and takes the proposal over as it stands.
use console_app::org_change_schedule::apply_due_org_changes;
use console_kernel_core::UserId;
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use time::Duration;
use uuid::Uuid;

use super::access_moves::{Manager, closing, held, holds, places, state, submit};
use super::fixture::{Tenant, day, seed, tenant, today};

/// A closing sent by somebody without access rights who proposed to move the first person's
/// access and to end the second's: `(drafter, change, accounts, grants)`.
async fn proposed(t: &Tenant) -> (Manager, String, [Uuid; 2], [Uuid; 2]) {
    let mut drafter = Manager::new(t, UserId::from_uuid(t.actor), "SUPER_ADMIN").await;
    let (team, moves, moved) = held(t, t.sites[0]).await;
    let (ends, ended) = holds(t, team, ("hr_basic", &["view"])).await;
    let id = closing(t, team, &day(3)).await;
    for (grant, to) in [(moved, Some(("WORKPLACE", t.workplaces[0]))), (ended, None)] {
        let (status, kept) = drafter.choose(t, &id, grant, to).await;
        assert_eq!(status, StatusCode::OK, "{kept}");
        assert_eq!(row(&kept, grant)["state"], "ASKED", "{kept}");
    }
    let (status, sent) = submit(t, &id).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    (drafter, id, [moves, ends], [moved, ended])
}

fn row(moves: &Value, grant: Uuid) -> &Value {
    let mut rows = moves["moves"].as_array().unwrap().iter();
    rows.find(|r| r["grantId"] == json!(grant)).unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn whoever_manages_the_access_takes_a_proposal_over(pool: PgPool) {
    let t = tenant(pool).await;
    let mut here = Manager::on(&t, ("WORKPLACE", "workplace_id", t.workplaces[0])).await;
    let (drafter, id, [moves, ends], [moved, ended]) = proposed(&t).await;

    assert_eq!(here.waiting().await, std::slice::from_ref(&id));
    let (_, open) = here.moves(&id).await;
    for grant in [moved, ended] {
        let row = row(&open, grant);
        assert_eq!(
            (&row["state"], &row["mayChoose"]),
            (&json!("ASKED"), &json!(true))
        );
    }
    let there = ("WORKPLACE", t.workplaces[0]);
    for (grant, to) in [(moved, Some(there)), (ended, None)] {
        let (status, kept) = here.choose(&t, &id, grant, to).await;
        assert_eq!(status, StatusCode::OK, "{kept}");
    }
    let (_, kept) = drafter.moves(&id).await;
    assert_eq!(row(&kept, moved)["state"], "MOVES", "{kept}");
    assert_eq!(row(&kept, ended)["state"], "ENDS", "{kept}");
    assert_eq!(here.waiting().await, [""; 0]);

    let on = today() + Duration::days(3);
    assert_eq!(apply_due_org_changes(&t.owner, on).await, Ok(1));
    assert_eq!(places(&t, moves).await, [t.workplaces[0]]);
    assert!(places(&t, ends).await.is_empty());
    assert_eq!(here.waiting().await, [""; 0]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_proposal_nobody_took_over_is_still_open_after_the_closing(pool: PgPool) {
    let t = tenant(pool).await;
    let here = Manager::on(&t, ("WORKPLACE", "workplace_id", t.workplaces[0])).await;
    let (_, id, accounts, grants) = proposed(&t).await;
    let on = today() + Duration::days(3);
    assert_eq!(apply_due_org_changes(&t.owner, on).await, Ok(1));
    let (_, open) = here.moves(&id).await;
    for (account, grant) in accounts.into_iter().zip(grants) {
        assert!(places(&t, account).await.is_empty());
        let row = row(&open, grant);
        assert_eq!(
            (&row["state"], &row["code"]),
            (&json!("NOT_MOVED"), &json!("undecided")),
            "{open}"
        );
    }
    assert_eq!(here.waiting().await, [id]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn access_can_be_ended_where_the_workplace_is_gone(pool: PgPool) {
    let t = tenant(pool).await;
    let mut drafter = Manager::drafter(&t).await;
    let (team, _, grant) = held(&t, t.sites[0]).await;
    let id = closing(&t, team, &day(3)).await;
    let gone = format!(
        "UPDATE workplaces SET voided_at = now(), void_reason_code = 'DUPLICATE' WHERE id = '{}'",
        t.workplaces[0]
    );
    seed(&t.owner, t.org, gone).await;
    let (status, kept) = drafter.choose(&t, &id, grant, None).await;
    assert_eq!((status, state(&kept)), (StatusCode::OK, "ENDS"), "{kept}");
}
