// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

/// A printed code of a plain employee asks the date of birth. The answer never says which of the two is wrong, a wrong
/// date is counted although its request is refused, and the company is named only to who holds both.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_printed_code_also_asks_the_date_of_birth(pool: PgPool) {
    let signing_key = SigningKey::generate();
    let service = build_router(
        app_state(
            pool.clone(),
            signing_key
                .to_pkcs8_pem(LineEnding::LF)
                .unwrap()
                .to_string(),
            signing_key
                .verifying_key()
                .to_public_key_pem(LineEnding::LF)
                .unwrap(),
        )
        .unwrap(),
    );
    console_platform_test_support::seed_consent_documents(&pool).await;
    let org = OrgId::one();
    let (_, issue) = first_code(&pool, "Cook", Some("1990-03-07")).await;
    let redeem = |body: Value| {
        let service = service.clone();
        async move {
            let response = post_raw(service, "/api/v1/auth/otp/redeem", None, body).await;
            let status = response.status();
            let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            let mut body: Value = serde_json::from_slice(&bytes).unwrap();
            // The request's own id differs in every answer.
            if let Some(error) = body["error"].as_object_mut() {
                error.retain(|key, _| key == "code" || key == "message");
            }
            (status, body)
        }
    };
    let code = issue.token.as_str();

    let (status, body) = redeem(json!({ "otp": code })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["code"], "birth_date_required");
    assert!(body.get("company_name").is_none());

    let counted = || async {
        sqlx::query_scalar::<_, i64>(
            "SELECT COALESCE(sum(attempts), 0)::bigint FROM auth_rate_limit WHERE endpoint = 'otp_redeem_failure'",
        )
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    let wrong_date = redeem(json!({ "otp": code, "birth_date": "900308" })).await;
    assert_eq!(counted().await, 0, "the wrong date has its own tries");
    let wrong_code = redeem(json!({ "otp": "AAAAA-00000", "birth_date": "900307" })).await;
    assert_eq!(counted().await, 1);
    assert_eq!(wrong_date.0, StatusCode::UNAUTHORIZED);
    assert_eq!(wrong_date, wrong_code, "the two answers must be the same");
    let left: i16 =
        sqlx::query_scalar("SELECT birth_date_tries FROM auth_bootstrap_credentials WHERE id = $1")
            .bind(issue.credential_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(left, 2, "the wrong date cost a try, the missing one none");

    let company: String = sqlx::query_scalar("SELECT name FROM organizations WHERE id = $1")
        .bind(*org.as_uuid())
        .fetch_one(&pool)
        .await
        .unwrap();
    let (status, body) = redeem(json!({ "otp": code, "birth_date": "900307" })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["company_name"], json!(company));
    assert_eq!(body["requires_passkey_setup"], true);

    // One handed out while no date was on file asks for none, not even after the number on file gave one.
    let (employee, undated) = first_code(&pool, "Waiter", None).await;
    sqlx::query("UPDATE employees SET birth_date = '1962-03-04' WHERE id = $1")
        .bind(employee)
        .execute(&pool)
        .await
        .unwrap();
    let (status, body) = redeem(json!({ "otp": undated.token.as_str() })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// A plain employee with an account and the first sign-in code printed for them.
async fn first_code(
    pool: &PgPool,
    name: &str,
    born: Option<&str>,
) -> (Uuid, BootstrapCredentialIssue) {
    let org = OrgId::one();
    let employee: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (org_id, company, name, birth_date, employment_status, \
                source_filename, source_sheet, source_row, source_key) \
         VALUES ($1, 'Co', $2, $3::text::date, 'ACTIVE', 'test', 'test', 1, $2) RETURNING id",
    )
    .bind(*org.as_uuid())
    .bind(name)
    .bind(born)
    .fetch_one(pool)
    .await
    .unwrap();
    let account = UserId::new();
    sqlx::query(
        "INSERT INTO users (id, org_id, employee_id, display_name) VALUES ($1, $2, $3, $4)",
    )
    .bind(*account.as_uuid())
    .bind(*org.as_uuid())
    .bind(employee)
    .bind(name)
    .execute(pool)
    .await
    .unwrap();
    let mut tx = pool.begin().await.unwrap();
    let (issue, _) = BootstrapCredentialStore::default()
        .issue_first_sign_in_tx(
            &mut tx,
            None,
            *account.as_uuid(),
            org,
            OffsetDateTime::now_utc(),
            Duration::hours(4),
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    (employee, issue)
}
