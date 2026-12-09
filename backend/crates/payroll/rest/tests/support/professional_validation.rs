// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
#[path = "../../../../docs/rest/tests/support/verified_storage.rs"]
mod verified_storage;
use verified_storage::seed_verified_storage_attestation;
#[path = "professional_fixture.rs"]
mod fixture;
pub(super) use fixture::{qualify, test_professional_record};

async fn command(
    rt: &PgPool,
    keys: &Keys,
    token: &str,
    path: &str,
    key: Uuid,
    body: &Value,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method("POST")
        .uri(path)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .header("idempotency-key", key.to_string())
        .body(Body::from(serde_json::to_vec(body).unwrap()))
        .unwrap();
    let response = app(rt.clone(), &keys.public_pem)
        .oneshot(request)
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn independently_reviewed_professional_record_qualifies_only_the_verified_payroll_run(
    pool: PgPool,
) {
    let keys = Keys::generate();
    let rt = runtime_role_pool(&pool).await;
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let maker = seed_user(&pool, org, "SUPER_ADMIN", None).await;
    let checker = seed_user(&pool, org, "SUPER_ADMIN", None).await;
    pay_view::grant_manage(&pool, org, maker, None).await;
    pay_view::grant_manage(&pool, org, checker, None).await;
    let mut maker_key = soft_passkey::SoftKey::enroll(&pool, org, maker).await;
    let mut checker_key = soft_passkey::SoftKey::enroll(&pool, org, checker).await;
    let a = keys.token(&pool, maker, org, "SUPER_ADMIN").await;
    let b = keys.token(&pool, checker, org, "SUPER_ADMIN").await;
    let employee = seed_employee(&pool, org, "Employee").await;
    let _recipient = seed_user(&pool, org, "MEMBER", Some(employee)).await;
    let run = seed_run(&pool, org, maker).await;
    let row = seed_verified_import_row(&pool, org).await;
    seed_calculable_line(&pool, org, run, employee, row).await;
    seed_period_lock(&pool, org).await;
    let prefix = format!("/api/v1/payroll/runs/{run}");
    for (action, body) in [
        ("close-attendance", Some(json!({"attest":true}))),
        ("calculate", None),
    ] {
        let (status, body) =
            send(&rt, &keys, "POST", &format!("{prefix}/{action}"), &a, body).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    // A planned company payment can exist while review is pending.
    sqlx::query("UPDATE payroll_draft_runs SET status='APPROVED' WHERE id=$1")
        .bind(run)
        .execute(&pool)
        .await
        .unwrap();
    let scheduled = (OffsetDateTime::now_utc() + Duration::days(1))
        .format(&Rfc3339)
        .unwrap();
    assert_eq!(
        send(
            &rt,
            &keys,
            "POST",
            &format!("{prefix}/schedule-disbursement"),
            &a,
            Some(json!({"scheduled_at":scheduled,"step_up":maker_key.step_up(&pool).await}))
        )
        .await
        .0,
        StatusCode::CREATED
    );
    let bank = format!("{prefix}/disbursement/attest");
    assert_eq!(
        send(
            &rt,
            &keys,
            "POST",
            &bank,
            &a,
            Some(json!({"status":"SUBMITTED_TO_BANK","step_up":maker_key.step_up(&pool).await}))
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    let path = format!("{prefix}/professional-validation");
    for (role, grant_pay) in [("MEMBER", true), ("SUPER_ADMIN", false)] {
        let reviewer = seed_user(&pool, org, role, None).await;
        if grant_pay {
            pay_view::grant_manage(&pool, org, reviewer, None).await;
        }
        let token = keys.token(&pool, reviewer, org, role).await;
        assert_eq!(
            send(&rt, &keys, "GET", &path, &token, None).await.0,
            StatusCode::FORBIDDEN,
            "reviewer needs both org-wide evidence access and scoped payroll management"
        );
    }
    let (status, view) = send(&rt, &keys, "GET", &path, &a, None).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert!(view["latest"].is_null());
    let original:Uuid=sqlx::query_scalar("INSERT INTO docs_evidence_objects(org_id,code,title,source_type,source_id,classification,admissibility_status,created_by,updated_by)
        VALUES ($1,'EV-PRO-TEST','Independent review','external_document','signed-professional-record','CONFIDENTIAL','ADMISSIBLE',$2,$2) RETURNING id")
        .bind(org.as_uuid()).bind(checker.as_uuid()).fetch_one(&pool).await.unwrap();
    let gate = test_professional_record()["release_gate"].clone();
    let input = json!({"action":"PROPOSE","expected_revision":0,"calculation_version":view["calculation_version"],
        "pay_date":view["pay_date"],"evidence_code":"EV-PRO-TEST","gate":gate});
    let key = Uuid::new_v4();
    assert_eq!(
        command(&rt, &keys, &a, &path, Uuid::new_v4(), &input)
            .await
            .0,
        StatusCode::CONFLICT
    );
    let media = seed_verified_storage_attestation(
        &pool,
        *org.as_uuid(),
        checker,
        "signed-review",
        SHA256_FIXTURE,
    )
    .await;
    sqlx::query("INSERT INTO docs_evidence_copies(org_id,evidence_object_id,copy_kind,storage_provider,storage_object_id,digest_sha256,content_type,size_bytes,created_by,source_evidence_media_id)
       VALUES ($1,$2,'ORIGINAL','test','signed-review',$3,'application/pdf',42,$4,$5)")
      .bind(org.as_uuid()).bind(original).bind(SHA256_FIXTURE).bind(checker.as_uuid()).bind(media.as_uuid()).execute(&pool).await.unwrap();
    let mut invalid = input.clone();
    invalid["gate"]["golden_cases"][0]["expected_total_employee_deductions_won"] = json!(1);
    assert_eq!(
        command(&rt, &keys, &a, &path, Uuid::new_v4(), &invalid)
            .await
            .0,
        StatusCode::CONFLICT
    );
    invalid = input.clone();
    invalid["pay_date"] = json!("2026-07-01");
    assert_eq!(
        command(&rt, &keys, &a, &path, Uuid::new_v4(), &invalid)
            .await
            .0,
        StatusCode::CONFLICT
    );
    let (status, id) = command(&rt, &keys, &a, &path, key, &input).await;
    assert_eq!(status, StatusCode::OK, "{id}");
    let (_, replay) = command(&rt, &keys, &a, &path, key, &input).await;
    assert_eq!(replay["error"]["code"], "command_applied", "{replay}");
    let approve = json!({"action":"APPROVE","proposal_id":id,"matches_professional_record":true,"observed_sha256":SHA256_FIXTURE});
    assert_eq!(
        command(&rt, &keys, &a, &path, Uuid::new_v4(), &approve)
            .await
            .0,
        StatusCode::CONFLICT
    );
    let mut mismatch = approve.clone();
    mismatch["observed_sha256"] = json!("f".repeat(64));
    assert_eq!(
        command(&rt, &keys, &b, &path, Uuid::new_v4(), &mismatch)
            .await
            .0,
        StatusCode::CONFLICT
    );
    let (status, reply) = command(&rt, &keys, &b, &path, Uuid::new_v4(), &approve).await;
    assert_eq!(status, StatusCode::OK, "{reply}");
    let ledger: Value =
        sqlx::query_scalar("SELECT legal_basis FROM payroll_draft_runs WHERE id=$1")
            .bind(run)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(ledger["release_gate"], gate);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM payroll_release_validations WHERE run_id=$1"
        )
        .bind(run)
        .fetch_one(&pool)
        .await
        .unwrap(),
        2
    );
    let (status, detail) = send(&rt, &keys, "GET", &prefix, &a, None).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["calculation"]["payable"], true, "{detail}");
    let (status, detail) = send(
        &rt,
        &keys,
        "POST",
        &bank,
        &a,
        Some(json!({"status":"SUBMITTED_TO_BANK","step_up":maker_key.step_up(&pool).await})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    sqlx::query("UPDATE docs_evidence_objects SET admissibility_status='BLOCKED' WHERE id=$1")
        .bind(original)
        .execute(&pool)
        .await
        .unwrap();
    let (status, detail) = send(
        &rt,
        &keys,
        "POST",
        &bank,
        &a,
        Some(json!({"status":"PAID","step_up":maker_key.step_up(&pool).await})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let (status, detail) = send(
        &rt,
        &keys,
        "POST",
        &format!("{prefix}/issue-payslips"),
        &b,
        Some(json!({"step_up":checker_key.step_up(&pool).await})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{detail}");
    assert_eq!(detail["error"]["code"], "legal_gate", "{detail}");
    sqlx::query("UPDATE docs_evidence_objects SET admissibility_status='ADMISSIBLE' WHERE id=$1")
        .bind(original)
        .execute(&pool)
        .await
        .unwrap();
    let (status, detail) = send(
        &rt,
        &keys,
        "POST",
        &format!("{prefix}/issue-payslips"),
        &b,
        Some(json!({"step_up":checker_key.step_up(&pool).await})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
}
