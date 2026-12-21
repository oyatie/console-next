// SPDX-License-Identifier: LicenseRef-Proprietary
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

pub(super) const FIXTURE_TAX_TABLE: &str = "NTS-간이세액표-fixture-row-v1";

pub(crate) async fn assert_uncalculated_run_detail(
    rt: &PgPool,
    keys: &super::Keys,
    run: Uuid,
    token: &str,
) {
    let (status, detail) = super::send(
        rt,
        keys,
        "GET",
        &format!("/api/v1/payroll/runs/{run}"),
        token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["calculation"], Value::Null);
    let line = &detail["lines"][0];
    for field in [
        "calculation_version",
        "gross_won",
        "deductions",
        "total_deductions_won",
        "net_won",
        "tax_table_version",
    ] {
        assert_eq!(
            line[field],
            Value::Null,
            "uncalculated line must keep {field} null"
        );
    }
}

pub(crate) fn assert_calculated_run_detail(calculated: &Value) {
    let calc = &calculated["calculation"];
    assert_eq!(calc["total_gross_won"], 3_000_000);
    assert_eq!(calc["total_deductions_won"], 373_300);
    assert_eq!(calc["total_net_won"], 2_626_700);
    let line = &calculated["lines"][0];
    assert_eq!(line["calculation_version"], 1);
    assert_eq!(line["gross_won"], 3_000_000);
    assert_eq!(line["total_deductions_won"], 373_300);
    assert_eq!(line["net_won"], 2_626_700);
    let tax_version = line["tax_table_version"]
        .as_str()
        .expect("tax_table_version");
    assert!(
        tax_version.starts_with("NTS-") && tax_version.ends_with("-fixture-row-v1"),
        "unexpected tax_table_version: {tax_version}"
    );
    let deductions = line["deductions"].as_array().expect("deductions array");
    assert_eq!(deductions.len(), 6);
    assert_eq!(deductions[0]["code"], "NATIONAL_PENSION");
}

pub(crate) async fn assert_issued_payslip_payload(pool: &PgPool, run: Uuid, itemized: bool) {
    let payload: Value = sqlx::query_scalar(
        "SELECT payload FROM inbox_docs WHERE kind = 'payslip' AND source_id = $1",
    )
    .bind(run.to_string())
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(payload["employee_display_name"], "Alice");
    if itemized {
        assert_eq!(
            payload["earning_items"],
            json!([
                {"bucket":"BASE","codes":["regular"],"amount_won":2_857_500},
                {"bucket":"BASE","codes":["time"],"amount_won":-7_500,"time_offset_for":"regular"},
                {"bucket":"PREMIUM","codes":["extended"],"amount_won":22_500},
                {"bucket":"ALLOWANCE","codes":["position"],"amount_won":127_500}
            ])
        );
        for private in [
            "earnings",
            "source_ref",
            "verified_by",
            "expected_register",
            "earnings_version",
            "reconciliation",
        ] {
            assert!(payload.get(private).is_none());
        }
        assert!(!payload.to_string().contains("private-verification"));
    } else {
        assert!(payload.get("earning_items").is_none());
    }
    let company = if itemized {
        // This fixture has a single entity revision and one registration.
        sqlx::query_scalar::<_, String>(
            "SELECT e.name FROM legal_entity_revisions e JOIN business_registrations r
               USING (org_id,legal_entity_id)
             JOIN payroll_draft_lines l USING (org_id,legal_entity_id)
             WHERE l.run_id=$1 AND NOT r.needs_confirmation AND r.voided_at IS NULL",
        )
        .bind(run)
        .fetch_one(pool)
        .await
        .unwrap()
    } else {
        "SAE".into()
    };
    assert_eq!(payload["employee_company"], company);
    assert_eq!(payload["overtime_hours"], if itemized { 1.0 } else { 2.5 });
    assert_eq!(payload["gross_won"], 3_000_000);
    assert_eq!(payload["total_deductions_won"], 373_300);
    assert_eq!(payload["net_won"], 2_626_700);
    assert_eq!(payload["calculation_version"], 1);
    let tax_version = payload["tax_table_version"]
        .as_str()
        .expect("payload tax_table_version");
    assert!(
        tax_version.starts_with("NTS-") && tax_version.ends_with("-fixture-row-v1"),
        "unexpected payload tax_table_version: {tax_version}"
    );
    assert_eq!(payload["deductions"].as_array().unwrap().len(), 6);
    for key in [
        "pay_date",
        "work_days",
        "regular_hours",
        "night_hours",
        "holiday_hours",
        "leave_used",
        "leave_remaining",
    ] {
        assert!(
            payload.get(key).is_some(),
            "payslip payload missing key {key}: {payload}"
        );
    }
}

pub(super) fn itemized_source(employee: Uuid, entry: Uuid, decision: Uuid) -> Value {
    json!({"wage_sources":[{
        "employee_id":employee,"expected_revision":0,"source_ref":"private-verification",
        "reconciliation":{"imported_gross_won":3000000,"items":[{
            "work":{"employee_id":employee,"work_date":"2026-06-02","from_minutes":1080,
                "to_minutes":1140,"entry_id":entry,"evidence_kind":"DECISION","evidence_id":decision},
            "pay_component":"OVERTIME","imported_won":22500,"entitlement_won":22500
        }]},
        "payroll":{
            "base_pay_won":2850000,
            "expected_register":{"gross_won":3000000,"deductions_won":373300,"net_won":2626700},
            "nts_tax_row":{"table_version":FIXTURE_TAX_TABLE,
                "monthly_income_tax_won":74350,"local_income_tax_won":7430},
            "earnings":{"subtotal_rounding":"EXACT","items":[
                {"bucket":"BASE","code":"regular","rate_won":15000,"supplement_won":0,
                 "divisor":1,"units_micros":190500000,"factor_bps":10000,"rounding":"EXACT"},
                {"bucket":"BASE","code":"time","rate_won":15000,"supplement_won":0,
                 "divisor":1,"units_micros":30000000,"units_divisor":60,"time_offset_for":"regular",
                 "factor_bps":10000,"rounding":"EXACT"},
                {"bucket":"PREMIUM","code":"extended","rate_won":15000,"supplement_won":0,
                 "divisor":1,"units_micros":1000000,"factor_bps":15000,"rounding":"EXACT"},
                {"bucket":"ALLOWANCE","code":"position","rate_won":127500,"supplement_won":0,
                 "divisor":1,"units_micros":1000000,"factor_bps":10000,"rounding":"EXACT"}
            ]}
        }
    }]})
}

pub(super) async fn assert_missing_lock_blocks_close(
    rt: &PgPool,
    keys: &super::Keys,
    run: Uuid,
    token: &str,
) {
    let (status, preflight) = super::send(
        rt,
        keys,
        "GET",
        &format!("/api/v1/payroll/runs/{run}/close-preflight"),
        token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{preflight}");
    assert_eq!(preflight["can_close"], false);
    let lock_check = preflight["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|check| check["key"] == "period_lock")
        .expect("period_lock check present");
    assert_eq!(lock_check["ok"], false);

    let (status, blocked) = super::send(
        rt,
        keys,
        "POST",
        &format!("/api/v1/payroll/runs/{run}/close-attendance"),
        token,
        Some(json!({"attest": true})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{blocked}");
    assert_eq!(blocked["error"]["code"], "preflight_blocked");
    assert_eq!(blocked["error"]["details"]["can_close"], false);
}
