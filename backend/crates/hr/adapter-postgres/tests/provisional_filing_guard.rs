// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod support;
#[path = "statutory/world.rs"]
mod world;

use console_hr_adapter_postgres::statutory::{PROVISIONAL_RATES_UNCONFIRMED, RequestFiling};
use http::StatusCode;
use sqlx::PgPool;
use support::principal;
use world::{register_rules, world};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn insurance_filing_request_in_2027_returns_409_provisional_rates_unconfirmed(pool: PgPool) {
    let w = world(&pool).await;
    let p = principal(w.tenant.org, w.user);
    let rules = register_rules(&pool).await;

    let body = RequestFiling {
        source_event_id: w.event,
        filing_kind: serde_json::from_value(serde_json::json!("MONTHLY_REMUNERATION"))
            .expect("known filing kind"),
        anchor_on: "2027-01-31".into(),
    };
    let err = w
        .tenant
        .hr
        .request_insurance_filing(p, "prov-guard-2027".into(), body, rules)
        .await
        .expect_err("2027 insurance filing request must be refused while rates are provisional");
    assert_eq!(err.status, StatusCode::CONFLICT);
    assert_eq!(err.code, PROVISIONAL_RATES_UNCONFIRMED);
    // The refusal names the deduction codes a January line carries as provisional.
    assert!(
        err.message
            .ends_with(": HEALTH_INSURANCE, LONG_TERM_CARE, EMPLOYMENT_INSURANCE"),
        "{}",
        err.message
    );
    let written: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM insurance_filing_requests WHERE org_id = $1 AND filing_kind = 'MONTHLY_REMUNERATION') \
              + (SELECT count(*) FROM insurance_filing_records WHERE org_id = $1 AND filing_kind = 'MONTHLY_REMUNERATION')",
    )
    .bind(w.tenant.org)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(written, 0, "a refused filing writes nothing");
}
