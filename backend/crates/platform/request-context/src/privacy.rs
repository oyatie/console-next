// SPDX-License-Identifier: LicenseRef-Proprietary
//! Exact published documents and session-family consent, shared by enrollment and protected requests.
use super::*;
use serde::{Deserialize, Serialize};
use sqlx::{Postgres, Transaction};

/// Refusal shown until the account accepts the current notice and terms.
pub const PRIVACY_CONSENT_REQUIRED_MESSAGE: &str =
    "required privacy notice and terms must be accepted before protected requests";

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct DocumentRef {
    pub version: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ConsentRefs {
    pub privacy: DocumentRef,
    pub terms: DocumentRef,
}

#[derive(Clone, Debug, Serialize)]
pub struct Document {
    pub version: String,
    pub sha256: String,
    pub body: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published_on: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PrivacyDocument {
    #[serde(flatten)]
    pub document: Document,
    pub policy_url: String,
    pub review_pending: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ConsentDocuments {
    #[serde(flatten)]
    pub terms: Document,
    pub privacy: PrivacyDocument,
}

impl ConsentDocuments {
    #[must_use]
    pub fn references(&self) -> ConsentRefs {
        let reference = |d: &Document| DocumentRef {
            version: d.version.clone(),
            sha256: d.sha256.clone(),
        };
        ConsentRefs {
            privacy: reference(&self.privacy.document),
            terms: reference(&self.terms),
        }
    }
}

/// Missing published text is an error; no caller may substitute a local stub.
pub async fn documents_in_tx(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<ConsentDocuments, sqlx::Error> {
    async fn latest(
        tx: &mut Transaction<'_, Postgres>,
        kind: &str,
    ) -> Result<(Document, Option<String>, bool), sqlx::Error> {
        let (version, sha256, body, url, review, published_on): (String, String, String, Option<String>, bool, String) = sqlx::query_as(
            "SELECT version, sha256, body, policy_url, review_pending, (published_at AT TIME ZONE 'UTC')::date::text FROM terms_documents \
             WHERE kind=$1 AND published_at <= now() ORDER BY published_at DESC, version DESC LIMIT 1")
            .bind(kind).fetch_one(tx.as_mut()).await?;
        Ok((
            Document {
                title: body
                    .lines()
                    .map(str::trim)
                    .find(|line| !line.is_empty())
                    .map(|line| line.strip_prefix("# ").unwrap_or(line).to_owned()),
                published_on: Some(published_on),
                version,
                sha256,
                body,
            },
            url,
            review,
        ))
    }
    let (terms, _, _) = latest(tx, "service_terms").await?;
    let (document, policy_url, review_pending) = latest(tx, "privacy_notice").await?;
    Ok(ConsentDocuments {
        terms,
        privacy: PrivacyDocument {
            document,
            policy_url: policy_url.ok_or(sqlx::Error::RowNotFound)?,
            review_pending,
        },
    })
}

pub async fn current_references_in_tx(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<ConsentRefs, sqlx::Error> {
    let (pv, ph, tv, th): (String, String, String, String) = sqlx::query_as(
        "SELECT p.version,p.sha256,t.version,t.sha256 \
         FROM (SELECT version,sha256 FROM terms_documents WHERE kind='privacy_notice' AND published_at<=now() ORDER BY published_at DESC,version DESC LIMIT 1) p \
         CROSS JOIN (SELECT version,sha256 FROM terms_documents WHERE kind='service_terms' AND published_at<=now() ORDER BY published_at DESC,version DESC LIMIT 1) t")
        .fetch_one(tx.as_mut()).await?;
    Ok(ConsentRefs {
        privacy: DocumentRef {
            version: pv,
            sha256: ph,
        },
        terms: DocumentRef {
            version: tv,
            sha256: th,
        },
    })
}

pub async fn accepted_at(
    pool: &PgPool,
    org: OrgId,
    user: uuid::Uuid,
) -> Result<Option<time::OffsetDateTime>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(org.to_string())
        .execute(tx.as_mut())
        .await?;
    let refs = serde_json::to_value(current_references_in_tx(&mut tx).await?)
        .map_err(|e| sqlx::Error::Decode(Box::new(e)))?;
    let at = sqlx::query_scalar(
        "SELECT (privacy_acceptance->>'accepted_at')::timestamptz FROM auth_refresh_token_families \
         WHERE org_id=$1 AND user_id=$2 AND privacy_acceptance @> $3 \
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(org.as_uuid())
    .bind(user)
    .bind(refs)
    .fetch_optional(tx.as_mut())
    .await?
    .flatten();
    tx.commit().await?;
    Ok(at)
}

/// A primary-key family lookup replaces a per-request audit-history scan.
pub async fn ensure_consent(
    pool: &PgPool,
    verifier: &JwtVerifier,
    headers: &HeaderMap,
) -> Result<(), RequestContextError> {
    let claims = verifier
        .verify_access_token(bearer_token(headers)?)
        .map_err(|_| RequestContextError::InvalidToken)?;
    consented_family(pool, &claims).await.map(|_| ())
}

/// The acting session family is also the one recorded in request audit events.
async fn consented_family(
    pool: &PgPool,
    claims: &AccessClaims,
) -> Result<uuid::Uuid, RequestContextError> {
    let org = OrgId::from_str(&claims.org).map_err(|_| RequestContextError::InvalidToken)?;
    let (family, home) = match &claims.actor_session {
        Some(actor) => (actor.family_id, actor.home_org),
        None => (
            claims
                .session_family_id
                .ok_or(RequestContextError::InvalidToken)?,
            org,
        ),
    };
    if family_accepted(pool, home, family).await? {
        Ok(family)
    } else {
        Err(RequestContextError::AccessScope(
            KernelError::forbidden(PRIVACY_CONSENT_REQUIRED_MESSAGE)
                .with_code("privacy_consent_required"),
        ))
    }
}

/// Whether the session family accepted the current documents, read in the family's home tenant.
/// A pool timeout on `begin` marks the request, so the app answers 503, not 500.
pub(crate) async fn family_accepted(
    pool: &PgPool,
    home: OrgId,
    family: uuid::Uuid,
) -> Result<bool, RequestContextError> {
    let unavailable = |e: sqlx::Error| RequestContextError::EffectivePolicy(e.to_string());
    let mut tx = pool.begin().await.map_err(|e| {
        RequestContextError::EffectivePolicy(console_platform_db::DbError::begin(e).to_string())
    })?;
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(home.to_string())
        .execute(tx.as_mut())
        .await
        .map_err(unavailable)?;
    let accepted = match family_accepted_in_tx(&mut tx, family).await {
        Ok(accepted) => accepted,
        Err(sqlx::Error::RowNotFound) => false,
        Err(error) => return Err(unavailable(error)),
    };
    tx.commit().await.map_err(unavailable)?;
    Ok(accepted)
}

/// The one predicate used at token issuance, request enforcement and live document changes.
pub async fn family_accepted_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    family: uuid::Uuid,
) -> Result<bool, sqlx::Error> {
    let refs = match current_references_in_tx(tx).await {
        Ok(refs) => serde_json::to_value(refs).map_err(|e| sqlx::Error::Decode(Box::new(e)))?,
        Err(sqlx::Error::RowNotFound) => return Ok(false),
        Err(error) => return Err(error),
    };
    sqlx::query_scalar("SELECT COALESCE(privacy_acceptance @> $2, false) FROM auth_refresh_token_families WHERE id=$1")
        .bind(family).bind(refs).fetch_one(tx.as_mut()).await
}

pub(super) async fn run_tenant(
    pool: &PgPool,
    claims: &AccessClaims,
    principal: Principal,
    mut request: Request,
    next: Next,
) -> axum::response::Response {
    let family = match consented_family(pool, claims).await {
        Ok(family) => family,
        Err(err) => return error_response_for(&err),
    };
    let org = principal.org_id;
    if let Some(module) = request
        .extensions()
        .get::<crate::tenant_module::TenantModule>()
        .copied()
        && let Some(response) = module.refusal(pool, org).await
    {
        return response;
    }
    let audit_context = request_audit_context(&request, Some(family));
    request.extensions_mut().insert(principal.clone());
    CURRENT_ORG
        .scope(
            org,
            CURRENT_AUDIT_CONTEXT.scope(
                audit_context.clone(),
                commands::run(pool, &principal, audit_context, request, next),
            ),
        )
        .await
}

pub(super) async fn run_platform(
    pool: &PgPool,
    verifier: &JwtVerifier,
    claims: AccessClaims,
    mut request: Request,
    next: Next,
) -> axum::response::Response {
    if let Err(err) = ensure_consent(pool, verifier, request.headers()).await {
        return error_response_for(&err);
    }
    let user_id = match UserId::from_str(&claims.sub) {
        Ok(id) => id,
        Err(_) => return error_response_for(&RequestContextError::InvalidToken),
    };
    request
        .extensions_mut()
        .insert(PlatformPrincipal::new(user_id));
    request.extensions_mut().insert(claims);
    next.run(request).await
}
