// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

pub(crate) fn test_professional_record() -> Value {
    json!({
        "release_gate": {
            "rate_table_version": console_payroll_domain::KR_RATE_TABLE_VERSION,
            "official_source_urls": [
                "https://www.nps.or.kr/pnsinfo/ntpsklg/getOHAF0038M0.do",
            ],
            // The case carries its own kernel inputs because the gate now
            // RE-EXECUTES it: 2026-06-30 is this run's period_end, which
            // lifecycle.rs passes as pay_date, and it sits inside both the
            // contribution-rate window and the pension base-limit window,
            // so these figures are the same ones the domain fixture pins.
            // The tax row matches seed_verified_import_row below.
            "golden_cases": [{
                "case_id": "GC-2026-06-A",
                "rate_table_version": console_payroll_domain::KR_RATE_TABLE_VERSION,
                "professionally_validated": true,
                "pay_date": "2026-06-30",
                "monthly_gross_pay_won": 3_000_000,
                "nts_tax_row": {
                    "table_version": "NTS-간이세액표-fixture-row-v1",
                    "monthly_income_tax_won": 74_350,
                    "local_income_tax_won": 7_430,
                },
                "expected_total_employee_deductions_won": 373_300,
            }],
            "professional_validation": {
                "reviewer_kind": "labor_attorney",
                "reviewed_on": "2026-07-01",
                "artifact_sha256": SHA256_FIXTURE,
                "reviewer_reference": "노무법인 검증 2026-07",
            },
        },
    })
}
