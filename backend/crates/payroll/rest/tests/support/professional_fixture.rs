// SPDX-License-Identifier: LicenseRef-Proprietary
use super::verified_storage::seed_verified_storage_attestation;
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

/// An independently checked, admissible test artifact for surrounding lifecycle journeys.
pub(crate) async fn qualify(pool: &PgPool, org: OrgId, run: Uuid, maker: UserId, checker: UserId) {
    use console_payroll_adapter_postgres::lifecycle::professional_release::{Review, apply};
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(org.as_uuid().to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    let ev_code = format!("EV-{}", run.simple().to_string().to_uppercase());
    let media =
        seed_verified_storage_attestation(pool, *org.as_uuid(), maker, &ev_code, SHA256_FIXTURE)
            .await;
    let copy:Uuid=sqlx::query_scalar("WITH e AS (INSERT INTO docs_evidence_objects(org_id,code,title,source_type,source_id,classification,admissibility_status,created_by,updated_by)
        VALUES($1,$2,'Reviewed test record','external_document',$2,'CONFIDENTIAL','ADMISSIBLE',$3,$3) RETURNING id)
        INSERT INTO docs_evidence_copies(org_id,evidence_object_id,copy_kind,storage_provider,storage_object_id,digest_sha256,content_type,size_bytes,created_by,source_evidence_media_id)
        SELECT $1,id,'ORIGINAL','test',$2,$4,'application/pdf',42,$3,$5 FROM e RETURNING id")
        .bind(org.as_uuid()).bind(&ev_code).bind(maker.as_uuid()).bind(SHA256_FIXTURE).bind(media.as_uuid()).fetch_one(tx.as_mut()).await.unwrap();
    assert!(!copy.is_nil());
    let (version,table,date):(i32,String,time::Date)=sqlx::query_as("SELECT c.version,c.tax_table_version,COALESCE(r.pay_date,r.period_end)
        FROM payroll_current_line_calculations c JOIN payroll_draft_runs r ON r.id=c.run_id WHERE r.id=$1 LIMIT 1").bind(run).fetch_one(tx.as_mut()).await.unwrap();
    let mut gate = test_professional_record()["release_gate"].clone();
    gate["golden_cases"][0]["nts_tax_row"]["table_version"] = json!(table);
    gate["golden_cases"][0]["pay_date"] = json!(date.to_string());
    let (proposal, _) = apply(
        &mut tx,
        *org.as_uuid(),
        *maker.as_uuid(),
        run,
        Uuid::new_v4(),
        Review::Propose {
            expected_revision: 0,
            calculation_version: version,
            pay_date: date,
            evidence_code: ev_code,
            gate,
        },
    )
    .await
    .unwrap();
    apply(
        &mut tx,
        *org.as_uuid(),
        *checker.as_uuid(),
        run,
        Uuid::new_v4(),
        Review::Approve {
            proposal_id: proposal,
            matches_professional_record: true,
            observed_sha256: SHA256_FIXTURE.into(),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}
