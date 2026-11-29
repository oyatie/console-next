// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use uuid::Uuid;

/// Store both confirmed object versions before the API creates the custody
/// record. Only the independently provisioned storage-attestor login can append.
#[derive(Debug, sqlx::FromRow)]
pub struct RetainedOriginal {
    pub request_sha256: String,
    pub bucket: String,
    pub original_key: String,
    pub original_version: String,
    pub original_sha256: String,
    pub original_size: i64,
    pub token_key: String,
    pub token_version: String,
    pub token_sha256: String,
    pub retain_until: Timestamp,
    pub tsa_generated_at: Timestamp,
    pub tsa_serial: String,
    pub tsa_anchors_sha256: String,
}

async fn begin_attestation(
    pool: &PgPool,
    org: OrgId,
) -> Result<Transaction<'static, Postgres>, PgDocsError> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(org.to_string())
        .execute(tx.as_mut())
        .await?;
    let valid: bool = sqlx::query_scalar(
            "SELECT current_user='console_evidence_attestor' AND session_user=current_user
                AND NOT (rolsuper OR rolbypassrls OR rolcreaterole OR rolcreatedb OR rolreplication OR rolinherit)
                AND NOT EXISTS(SELECT 1 FROM pg_auth_members m WHERE m.member=r.oid)
             FROM pg_roles r WHERE rolname=current_user"
        ).fetch_one(tx.as_mut()).await?;
    if !valid {
        return Err(KernelError::forbidden("invalid storage-attestation credential").into());
    }
    Ok(tx)
}

/// Uploads share an organization fence with the governed erase command. The
/// durable intent survives a failed or interrupted object-store transfer.
pub async fn upload_fence(
    pool: &PgPool,
    org: OrgId,
) -> Result<Transaction<'static, Postgres>, PgDocsError> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT set_config('app.current_org',$1,true),pg_advisory_xact_lock_shared(hashtextextended('docs-intake:'||$1,0))")
        .bind(org.to_string()).execute(tx.as_mut()).await?;
    let active: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM organizations WHERE id=$1 AND status='ACTIVE')",
    )
    .bind(org.as_uuid())
    .fetch_one(tx.as_mut())
    .await?;
    if !active {
        return Err(
            KernelError::conflict("evidence intake requires an active organization").into(),
        );
    }
    Ok(tx)
}

pub async fn reserve(
    pool: &PgPool,
    org: OrgId,
    actor: UserId,
    id: EvidenceObjectId,
    request: &str,
    bucket: &str,
    deadline: Timestamp,
) -> Result<(String, Timestamp), PgDocsError> {
    let mut tx = begin_attestation(pool, org).await?;
    sqlx::query(
        "INSERT INTO docs_retained_uploads(org_id,object_id,actor_id,request_sha256,bucket,retain_until)
        VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(org_id,object_id) DO NOTHING",
    )
    .bind(org.as_uuid())
    .bind(id.as_uuid())
    .bind(actor.as_uuid())
    .bind(request)
    .bind(bucket)
    .bind(deadline)
    .execute(tx.as_mut())
    .await?;
    let result:Option<(String,Timestamp)>=sqlx::query_as("SELECT bucket,retain_until FROM docs_retained_uploads WHERE org_id=$1 AND object_id=$2 AND actor_id=$3 AND request_sha256=$4")
        .bind(org.as_uuid()).bind(id.as_uuid()).bind(actor.as_uuid()).bind(request).fetch_optional(tx.as_mut()).await?;
    let deadline =
        result.ok_or_else(|| KernelError::conflict("evidence upload key already used"))?;
    tx.commit().await?;
    Ok(deadline)
}

impl RetainedOriginal {
    pub async fn find(
        pool: &PgPool,
        org: OrgId,
        id: EvidenceObjectId,
    ) -> Result<Option<Self>, PgDocsError> {
        with_org_conn(pool, org, move |tx| {
            Box::pin(async move {
                Ok(
                    sqlx::query_as("SELECT * FROM docs_retained_originals WHERE object_id=$1")
                        .bind(id.as_uuid())
                        .fetch_optional(tx.as_mut())
                        .await?,
                )
            })
        })
        .await
    }

    pub async fn register(
        self,
        pool: &PgPool,
        org: OrgId,
        actor: UserId,
        id: EvidenceObjectId,
    ) -> Result<Self, PgDocsError> {
        let mut tx = begin_attestation(pool, org).await?;
        sqlx::query("INSERT INTO docs_retained_originals(org_id,object_id,actor_id,request_sha256,bucket,original_key,
           original_version,original_sha256,original_size,token_key,token_version,token_sha256,retain_until,tsa_generated_at,tsa_serial,tsa_anchors_sha256)
           VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16) ON CONFLICT(org_id,object_id) DO NOTHING")
            .bind(org.as_uuid()).bind(id.as_uuid()).bind(actor.as_uuid()).bind(&self.request_sha256).bind(&self.bucket)
            .bind(&self.original_key).bind(&self.original_version).bind(&self.original_sha256).bind(self.original_size)
            .bind(&self.token_key).bind(&self.token_version).bind(&self.token_sha256).bind(self.retain_until).bind(self.tsa_generated_at).bind(&self.tsa_serial).bind(&self.tsa_anchors_sha256)
            .execute(tx.as_mut()).await?;
        let result: Self =
            sqlx::query_as("SELECT * FROM docs_retained_originals WHERE object_id=$1")
                .bind(id.as_uuid())
                .fetch_one(tx.as_mut())
                .await?;
        if result.request_sha256 != self.request_sha256 {
            return Err(KernelError::conflict("upload request was already used").into());
        }
        tx.commit().await?;
        Ok(result)
    }
}

pub(super) async fn previously_registered(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    object: EvidenceObjectId,
    actor: UserId,
    request: &str,
) -> Result<Option<EvidenceObjectDetail>, PgDocsError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(object.to_string())
        .execute(tx.as_mut())
        .await?;
    let receipt: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT actor_id,request_sha256 FROM docs_retained_originals
        WHERE org_id=$1 AND object_id=$2",
    )
    .bind(org.as_uuid())
    .bind(object.as_uuid())
    .fetch_optional(tx.as_mut())
    .await?;
    if !receipt.is_some_and(|(owner, digest)| owner == *actor.as_uuid() && digest == request) {
        return Err(
            KernelError::conflict("retained original must match this upload and actor").into(),
        );
    }
    fetch_detail_tx(tx, object).await
}
