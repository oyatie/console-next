// SPDX-License-Identifier: LicenseRef-Proprietary
#[cfg(all(test, feature = "test-seaweedfs"))]
mod live_tests;
mod record;
mod timestamp;
use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use console_docs_adapter_postgres::retained::{self, RetainedOriginal};
use console_docs_application::{
    CreateEvidenceObjectCommand, RegisterEvidenceCopyInput, TimestampAuthorityProofInput,
};
use console_docs_domain::{
    EvidenceSourceRef, EvidenceStorageRef, Sha256Digest, TsaProofStatus, WormStorageStatus,
};
use console_platform_storage::SeaweedS3Storage;
use record::creation;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::path::PathBuf;
use tokio::sync::Semaphore;

pub const TIMESTAMPED_PATH: &str = "/api/v1/evidence/objects/timestamped";
const MAX_ORIGINAL: usize = 16 * 1024 * 1024;
const MAX_TOKEN: usize = 128 * 1024;

pub(crate) struct Intake {
    storage: SeaweedS3Storage,
    anchors: PathBuf,
    openssl: PathBuf,
    attestor: PgPool,
    retention_days: i64,
    concurrency: Semaphore,
}

impl Intake {
    pub(crate) fn configured(storage: SeaweedS3Storage) -> Option<Arc<Self>> {
        let anchors = PathBuf::from(std::env::var_os("CONSOLE_EVIDENCE_TSA_CA_FILE")?);
        let retention_days = std::env::var("CONSOLE_EVIDENCE_RETENTION_DAYS")
            .ok()?
            .parse()
            .ok()?;
        if !anchors.is_absolute() || !(1..=36525).contains(&retention_days) {
            return None;
        }
        let openssl = std::env::var_os("CONSOLE_EVIDENCE_OPENSSL_BIN")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/usr/bin/openssl"));
        if !openssl.is_absolute() || !openssl.is_file() || !anchors.is_file() {
            return None;
        }
        let connection = match std::env::var_os("CONSOLE_EVIDENCE_ATTESTOR_DATABASE_URL_FILE") {
            Some(path) => std::fs::read_to_string(path).ok()?,
            None => std::env::var("CONSOLE_EVIDENCE_ATTESTOR_DATABASE_URL").ok()?,
        };
        let attestor = PgPoolOptions::new()
            .max_connections(2)
            .connect_lazy(connection.trim())
            .ok()?;
        Some(Arc::new(Self {
            storage,
            anchors,
            openssl,
            attestor,
            retention_days,
            concurrency: Semaphore::new(2),
        }))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Upload {
    title: String,
    source_reference: String,
    original_base64: String,
    timestamp_token_base64: String,
}

fn invalid(message: &str) -> RestError {
    RestError::from_kernel(KernelError::validation(message))
}
fn bytes(raw: String, limit: usize) -> Result<Vec<u8>, RestError> {
    if raw.is_empty() || raw.len() > limit.div_ceil(3) * 4 {
        return Err(invalid(
            "document or token size is outside the supported range",
        ));
    }
    STANDARD
        .decode(raw)
        .ok()
        .filter(|v| !v.is_empty() && v.len() <= limit)
        .ok_or_else(|| invalid("expected bounded base64-encoded document and token bytes"))
}
fn digest(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}
fn command_digest(fields: &[&str]) -> String {
    let mut hasher = Sha256::new();
    for value in fields {
        hasher.update((value.len() as u64).to_be_bytes());
        hasher.update(value.as_bytes());
    }
    hex::encode(hasher.finalize())
}

pub(crate) async fn register(
    State(state): State<DocsRestState>,
    headers: HeaderMap,
    Json(upload): Json<Upload>,
) -> Result<Json<EvidenceObjectDetail>, RestError> {
    let actor = authorize(&state, &headers, Feature::RoleManage).await?;
    authorize_org_wide(&actor, Action::new(Feature::EvidenceAttach))
        .map_err(RestError::from_kernel)?;
    let key = headers
        .get("idempotency-key")
        .and_then(|s| s.to_str().ok())
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or_else(|| invalid("a UUID idempotency key is required"))?;
    receive(&state, actor.org_id, actor.user_id, key, upload).await
}

async fn receive(
    state: &DocsRestState,
    org: console_kernel_core::OrgId,
    actor: UserId,
    key: Uuid,
    upload: Upload,
) -> Result<Json<EvidenceObjectDetail>, RestError> {
    let intake = state
        .intake
        .as_ref()
        .ok_or_else(|| RestError::unavailable("timestamped evidence intake is not configured"))?;
    let _permit = intake
        .concurrency
        .try_acquire()
        .map_err(|_| RestError::unavailable("evidence intake is busy"))?;
    let title = upload.title.trim();
    let reference = upload.source_reference.trim();
    if title.is_empty()
        || title.chars().count() > 200
        || reference.is_empty()
        || reference.chars().count() > 120
    {
        return Err(invalid(
            "a document title and professional source reference are required",
        ));
    }
    let original = bytes(upload.original_base64, MAX_ORIGINAL)?;
    let token = bytes(upload.timestamp_token_base64, MAX_TOKEN)?;
    let original_hash = digest(&original);
    let token_hash = digest(&token);
    let request = command_digest(&[title, reference, &original_hash, &token_hash]);
    let mut id_hash = Sha256::new();
    for id in [org.as_uuid(), actor.as_uuid(), &key] {
        id_hash.update(id.as_bytes());
    }
    let mut id_bytes = [0; 16];
    id_bytes.copy_from_slice(&id_hash.finalize()[..16]);
    let id = EvidenceObjectId::from_uuid(uuid::Builder::from_custom_bytes(id_bytes).into_uuid());
    let previous = RetainedOriginal::find(state.docs.pool(), org, id)
        .await
        .map_err(RestError::from_docs)?;
    let receipt = if let Some(row) = previous {
        if row.request_sha256 != request {
            return Err(RestError::from_kernel(KernelError::conflict(
                "upload key already used",
            )));
        }
        row
    } else {
        let stamp = timestamp::verify(&intake.openssl, &intake.anchors, &token, &original_hash)
            .await
            .map_err(|e| match e {
                timestamp::TimestampError::Invalid => RestError {
                    status: StatusCode::UNPROCESSABLE_ENTITY,
                    code: "evidence_timestamp_invalid",
                    message: "untrusted timestamp token or document imprint mismatch".into(),
                },
                timestamp::TimestampError::Unavailable => {
                    RestError::unavailable("timestamp verification service unavailable")
                }
            })?;
        let now = OffsetDateTime::now_utc();
        let deadline = (now.date() + time::Duration::days(intake.retention_days + 1))
            .midnight()
            .assume_utc();
        let (bucket, deadline) = retained::reserve(
            &intake.attestor,
            org,
            actor,
            id,
            &request,
            &state.worm_bucket,
            deadline,
        )
        .await
        .map_err(RestError::from_docs)?;
        let fence = retained::upload_fence(state.docs.pool(), org)
            .await
            .map_err(RestError::from_docs)?;
        if deadline <= now {
            return Err(invalid("expired upload intent requires a fresh command"));
        }
        let bucket = bucket.as_str();
        let store = |kind: &str, data: Vec<u8>| {
            let hash = Sha256::digest(&data);
            let checksum = STANDARD.encode(hash);
            let key = format!("evidence/{org}/{id}/{kind}");
            async move {
                intake
                    .storage
                    .put_retained_document(bucket, &key, data, &checksum, deadline)
                    .await
                    .map_err(|_| {
                        RestError::evidence_store_unavailable(
                            "could not verify the retained document version",
                        )
                    })
            }
        };
        let size = original.len() as i64;
        let (document, proof) = tokio::time::timeout(std::time::Duration::from_secs(20), async {
            tokio::try_join!(store("original", original), store("timestamp", token))
        })
        .await
        .map_err(|_| RestError::evidence_store_unavailable("retained upload timed out"))??;
        let receipt = RetainedOriginal {
            request_sha256: request.clone(),
            bucket: bucket.into(),
            original_key: document.key,
            original_version: document.version_id,
            original_sha256: original_hash,
            original_size: size,
            token_key: proof.key,
            token_version: proof.version_id,
            token_sha256: token_hash,
            retain_until: document.retain_until.min(proof.retain_until),
            tsa_generated_at: stamp.generated,
            tsa_serial: stamp.serial,
            tsa_anchors_sha256: stamp.anchors_sha256,
        }
        .register(&intake.attestor, org, actor, id)
        .await
        .map_err(RestError::from_docs)?;
        fence
            .commit()
            .await
            .map_err(|_| RestError::unavailable("storage receipt could not be confirmed"))?;
        receipt
    };
    let command = creation(actor, id, title, reference, receipt).map_err(RestError::from_kernel)?;
    state
        .docs
        .create_retained_object(command, id, request)
        .await
        .map(Json)
        .map_err(RestError::from_docs)
}

pub(crate) async fn capability(
    State(state): State<DocsRestState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, RestError> {
    let principal = authorize(&state, &headers, Feature::EvidenceAttach).await?;
    let allowed = state.intake.is_some()
        && authorize_org_wide(&principal, Action::new(Feature::RoleManage)).is_ok();
    Ok(Json(serde_json::json!({"can_upload":allowed})))
}
