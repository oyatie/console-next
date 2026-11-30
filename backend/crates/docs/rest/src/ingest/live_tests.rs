// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_kernel_core::OrgId;
use console_platform_storage::S3StorageConfig;
use console_platform_test_support::{
    grant_console_rt, runtime_role_pool, seed_admin_user_rls_off, seed_org_rls_off,
};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

struct Fixtures(PathBuf);
impl Fixtures {
    fn new(openssl: &Path) -> Self {
        let dir = env::temp_dir().join(format!("timestamped-evidence-{}", Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let status = Command::new("sh")
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/support/generate_ts.sh"
            ))
            .arg(&dir)
            .arg(openssl)
            .status()
            .unwrap();
        assert!(status.success());
        Self(dir)
    }
    fn file(&self, name: &str) -> Vec<u8> {
        fs::read(self.0.join(name)).unwrap()
    }
}
impl Drop for Fixtures {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn register_verified_timestamp_and_versioned_original_on_seaweed(pool: PgPool) {
    let openssl = env::split_paths(&env::var_os("PATH").unwrap())
        .map(|d| d.join("openssl"))
        .find(|p| p.is_file())
        .unwrap();
    let valid = Fixtures::new(&openssl);
    let foreign = Fixtures::new(&openssl);
    let org = OrgId::new();
    seed_org_rls_off(&pool, *org.as_uuid(), "EV").await;
    let actor = seed_admin_user_rls_off(&pool, *org.as_uuid()).await;
    grant_console_rt(
        &pool,
        &[
            "GRANT SELECT,INSERT ON audit_events TO console_rt",
            "GRANT SELECT ON users,organizations TO console_rt",
        ],
    )
    .await;
    let runtime = runtime_role_pool(&pool).await;
    let attestor = PgPoolOptions::new()
        .after_connect(|conn, _| {
            Box::pin(async move {
                sqlx::query("SET SESSION AUTHORIZATION console_evidence_attestor")
                    .execute(conn)
                    .await?;
                Ok(())
            })
        })
        .connect_with(pool.connect_options().as_ref().clone())
        .await
        .unwrap();
    let bucket = format!("evidence-{}", Uuid::new_v4().simple());
    let storage = SeaweedS3Storage::from_config(&S3StorageConfig {
        endpoint_url: env::var("CONSOLE_STORAGE_TEST_S3_ENDPOINT").unwrap(),
        region: "us-east-1".into(),
        access_key_id: env::var("AWS_ACCESS_KEY_ID").unwrap(),
        secret_access_key: env::var("AWS_SECRET_ACCESS_KEY").unwrap(),
        primary_bucket: bucket.clone(),
        replica_bucket: bucket.clone(),
        force_path_style: true,
    })
    .await
    .unwrap();
    storage.create_bucket(&bucket, true).await.unwrap();
    let mut state = DocsRestState::new(
        PgDocsStore::new(runtime.clone()),
        PgGovernanceStore::new(runtime.clone()),
        Some(Arc::new(storage.clone())),
        bucket.clone(),
        None,
    );
    state.version_store = Some(storage.clone());
    state.intake = Some(Arc::new(Intake {
        storage: storage.clone(),
        verifier: timestamp::Verifier::OpenSsl(openssl),
        anchors: valid.0.join("root.pem"),
        attestor,
        retention_days: 10,
        concurrency: Semaphore::new(2),
    }));
    let original = valid.file("original");
    let token = valid.file("token.der");
    let upload = |data: &[u8], proof: &[u8]| Upload {
        title: "Professional test evidence".into(),
        source_reference: "Reference 42".into(),
        original_base64: STANDARD.encode(data),
        timestamp_token_base64: STANDARD.encode(proof),
    };
    console_platform_request_context::scope_org(org, async {
        let key = Uuid::new_v4();
        for (record, proof) in [
            (b"changed".as_ref(), token.clone()),
            (&original, foreign.file("token.der")),
            (&original, b"invalid DER".to_vec()),
        ] {
            let result = receive(&state, org, actor, key, upload(record, &proof))
                .await
                .unwrap_err();
            assert_eq!(result.status, StatusCode::UNPROCESSABLE_ENTITY);
        }
        let detail = receive(&state, org, actor, key, upload(&original, &token))
            .await
            .unwrap()
            .0;
        assert_eq!(
            detail.object.admissibility_status,
            AdmissibilityStatus::Admissible
        );
        let copy = &detail.copies[0];
        let proof = &detail.tsa_proofs[0];
        assert_eq!(copy.worm_status, WormStorageStatus::Verified);
        assert_eq!(copy.digest_sha256.as_str(), digest(&original));
        assert_eq!(proof.status, TsaProofStatus::Verified);
        assert_eq!(
            proof.token_digest_sha256.as_ref().unwrap().as_str(),
            digest(&token)
        );
        let report = state
            .verify_object_fixity(
                actor,
                detail.object.id,
                TraceContext::generate(),
                OffsetDateTime::now_utc(),
            )
            .await
            .unwrap();
        assert_eq!(report.outcome, VerifyOutcome::Verified);
        let deletion = storage
            .delete_object_version(
                &bucket,
                &copy.storage.object_id,
                copy.storage.version_id.as_ref().unwrap(),
            )
            .await;
        assert!(matches!(
            deletion,
            Err(console_platform_storage::StorageError::Response { status: 403, .. })
        ));
        let replay = receive(&state, org, actor, key, upload(&original, &token))
            .await
            .unwrap()
            .0;
        assert_eq!(replay.object.id, detail.object.id);
        assert_eq!(
            receive(&state, org, actor, key, upload(b"changed", &token))
                .await
                .unwrap_err()
                .status,
            StatusCode::CONFLICT
        );
        let forged = sqlx::query("INSERT INTO docs_retained_originals(org_id) VALUES($1)")
            .bind(org.as_uuid())
            .execute(&runtime)
            .await
            .unwrap_err();
        assert_eq!(
            forged.as_database_error().unwrap().code().as_deref(),
            Some("42501")
        );
    })
    .await;
}
