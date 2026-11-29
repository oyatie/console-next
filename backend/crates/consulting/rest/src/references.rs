// SPDX-License-Identifier: LicenseRef-Proprietary
//! A reviewer binds the exact revision inspected. Source identities and revisions
//! come from their owners; the client cannot supply a label, evaluator or tenant.
use super::*;
use console_reporting_domain::KPI_DEFINITIONS;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(super) enum SourceKind {
    Document,
    Evidence,
    KpiDefinition,
    OntologyInstance,
}

impl SourceKind {
    fn key(self) -> &'static str {
        match self {
            Self::Document => "DOCUMENT",
            Self::Evidence => "EVIDENCE",
            Self::KpiDefinition => "KPI_DEFINITION",
            Self::OntologyInstance => "ONTOLOGY_INSTANCE",
        }
    }

    fn require_source(self, actor: &Principal) -> Result<(), RestError> {
        require(actor, true)?;
        let source_permission = match self {
            Self::Document => Feature::LifecycleManage,
            Self::Evidence => Feature::EvidenceAttach,
            Self::KpiDefinition => Feature::KpiRead,
            Self::OntologyInstance => Feature::RoleManage,
        };
        permit_organization(actor, source_permission).map_err(RestError::kernel)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct SourceQuery {
    kind: SourceKind,
    offset: Option<i64>,
    q: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct BindReference {
    kind: SourceKind,
    source_id: Uuid,
    source_version: String,
}

#[derive(Clone, Serialize, sqlx::FromRow)]
pub(super) struct Source {
    id: Uuid,
    label: String,
    version: String,
}

#[derive(Serialize)]
pub(super) struct Sources {
    items: Vec<Source>,
    next_offset: Option<i64>,
}

#[derive(Serialize)]
pub(super) struct BoundReference {
    id: Uuid,
}

// All returned columns are source-owned metadata. Document versions are immutable.
// Evidence must have an admissible, undisposed original. Ontology snapshots pin the
// current effective revision of an active/locked instance and published object type.
macro_rules! source_page {
    ($projection:literal) => {
        concat!(
            "SELECT id,label,version FROM (",
            $projection,
            ") source WHERE ($2::uuid IS NULL OR source.id=$2)
            AND (strpos(lower(source.label),lower($3))>0 OR source.id::text=$3)
            ORDER BY source.label,source.id LIMIT 31 OFFSET $4"
        )
    };
}
const DOCUMENTS: &str = source_page!(
    "SELECT id, document_ref AS label, concat(version_no, ':', content_hash) AS version
    FROM document_versions WHERE org_id=$1"
);
const EVIDENCE: &str = source_page!("SELECT e.id, e.code || ' · ' || e.title AS label,
    concat(c.digest_sha256, ':', extract(epoch from e.updated_at)) AS version FROM docs_evidence_objects e
    JOIN LATERAL (SELECT digest_sha256 FROM docs_evidence_copies WHERE org_id=e.org_id AND evidence_object_id=e.id
        AND copy_kind='ORIGINAL' ORDER BY created_at DESC,id DESC LIMIT 1) c ON true
    WHERE e.org_id=$1 AND e.admissibility_status='ADMISSIBLE' AND e.current_custody_stage NOT IN ('DISPOSED','DISPOSAL_REQUESTED')");
const ONTOLOGY: &str = source_page!("SELECT i.id, t.title || ' · ' || i.title AS label,
    concat(r.version, ':', r.row_hash) AS version FROM ont_instances i
    JOIN ont_instance_revisions r ON r.org_id=i.org_id AND r.instance_id=i.id AND r.id=i.current_revision_id
    JOIN ont_object_types t ON t.org_id=i.org_id AND t.id=i.object_type_id
    WHERE i.org_id=$1 AND i.lifecycle_state IN ('active','locked') AND t.lifecycle_state='published'
    AND r.valid_from <= now() AND (r.valid_to IS NULL OR r.valid_to > now())");

async fn lookup(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    kind: SourceKind,
    id: Option<Uuid>,
    search: &str,
    offset: i64,
) -> Result<Vec<Source>, DbError> {
    let projection = match kind {
        SourceKind::Document => DOCUMENTS,
        SourceKind::Evidence => EVIDENCE,
        SourceKind::OntologyInstance => ONTOLOGY,
        SourceKind::KpiDefinition => {
            let mut rows = Vec::new();
            for definition in KPI_DEFINITIONS {
                let metric = serde_json::to_value(definition.metric)
                    .map_err(|e| DbError::CodeIssuance(e.to_string()))?;
                let label = metric
                    .as_str()
                    .ok_or_else(|| DbError::CodeIssuance("invalid reporting metric".into()))?
                    .to_owned();
                if id.is_none_or(|id| id == definition.id) && label.contains(&search.to_lowercase())
                {
                    rows.push(Source {
                        id: definition.id,
                        label,
                        version: definition.revision.to_string(),
                    });
                }
            }
            rows.sort_by(|a, b| a.label.cmp(&b.label));
            return Ok(rows
                .into_iter()
                .skip(usize::try_from(offset).unwrap_or(usize::MAX))
                .take(31)
                .collect());
        }
    };
    Ok(sqlx::query_as(projection)
        .bind(org)
        .bind(id)
        .bind(search)
        .bind(offset)
        .fetch_all(tx.as_mut())
        .await?)
}

pub(super) async fn list(
    State(state): State<ConsultingRestState>,
    headers: HeaderMap,
    Query(params): Query<SourceQuery>,
) -> Result<Json<Sources>, RestError> {
    let actor = principal(&state, &headers).await?;
    params.kind.require_source(&actor)?;
    let offset = params.offset.unwrap_or(0);
    let search = params.q.unwrap_or_default();
    if !(0..=i64::MAX - 31).contains(&offset) || search.chars().count() > 200 {
        return Err(RestError::kernel(KernelError::validation(
            "invalid source search or offset",
        )));
    }
    let org = actor.org_id;
    let mut items = with_org_conn(&state.pool, org, move |tx| {
        Box::pin(async move {
            lookup(tx, *org.as_uuid(), params.kind, None, search.trim(), offset).await
        })
    })
    .await
    .map_err(RestError::db)?;
    let next_offset = (items.len() > 30).then_some(offset + 30);
    items.truncate(30);
    Ok(Json(Sources { items, next_offset }))
}

const FIND_BINDING: &str = "SELECT id FROM consulting_reference_bindings
    WHERE org_id=$1 AND source_kind=$2 AND source_id=$3 AND source_version=$4";

pub(super) async fn binding(
    State(state): State<ConsultingRestState>,
    headers: HeaderMap,
    Query(input): Query<BindReference>,
) -> Result<Json<BoundReference>, RestError> {
    let actor = principal(&state, &headers).await?;
    input.kind.require_source(&actor)?;
    let org = actor.org_id;
    let id = with_org_conn(&state.pool, org, move |tx| {
        Box::pin(async move {
            Ok::<Option<Uuid>, DbError>(
                sqlx::query_scalar(FIND_BINDING)
                    .bind(org.as_uuid())
                    .bind(input.kind.key())
                    .bind(input.source_id)
                    .bind(input.source_version)
                    .fetch_optional(tx.as_mut())
                    .await?,
            )
        })
    })
    .await
    .map_err(RestError::db)?
    .ok_or_else(|| {
        RestError::new(
            StatusCode::NOT_FOUND,
            "reference_not_found",
            "reviewed source revision was not found",
        )
    })?;
    Ok(Json(BoundReference { id }))
}
pub(super) async fn bind(
    State(state): State<ConsultingRestState>,
    headers: HeaderMap,
    Json(input): Json<BindReference>,
) -> Result<(StatusCode, Json<BoundReference>), RestError> {
    let actor = principal(&state, &headers).await?;
    input.kind.require_source(&actor)?;
    if input.source_version.trim().is_empty() || input.source_version.len() > 256 {
        return Err(RestError::kernel(KernelError::validation(
            "invalid source version",
        )));
    }
    let org = actor.org_id;
    let (id, created) = with_audits(&state.pool, org, move |tx| {
        Box::pin(record_review(tx, actor, input))
    })
    .await
    .map_err(RestError::conflict_or_db)?;
    Ok((
        if created {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        Json(BoundReference { id }),
    ))
}

async fn record_review(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    actor: Principal,
    input: BindReference,
) -> Result<((Uuid, bool), Vec<AuditEvent>), DbError> {
    let org = actor.org_id;
    let available = lookup(tx, *org.as_uuid(), input.kind, Some(input.source_id), "", 0).await?;
    if !available
        .iter()
        .any(|source| source.version == input.source_version)
    {
        return Err(DbError::Sqlx(sqlx::Error::Protocol(
            "source revision changed or is unavailable".into(),
        )));
    }
    let inserted: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO consulting_reference_bindings(org_id,source_kind,source_id,source_version,evaluated_by)
         VALUES($1,$2,$3,$4,$5) ON CONFLICT(org_id,source_kind,source_id,source_version) DO NOTHING RETURNING id"
    )
    .bind(org.as_uuid()).bind(input.kind.key()).bind(input.source_id).bind(&input.source_version)
    .bind(actor.user_id.as_uuid()).fetch_optional(tx.as_mut()).await?;
    let Some(id) = inserted else {
        let id = sqlx::query_scalar(FIND_BINDING)
            .bind(org.as_uuid())
            .bind(input.kind.key())
            .bind(input.source_id)
            .bind(&input.source_version)
            .fetch_one(tx.as_mut())
            .await?;
        return Ok(((id, false), vec![]));
    };
    let context = current_audit_context()
        .ok_or_else(|| DbError::CodeIssuance("missing reference review audit context".into()))?;
    let action = AuditAction::new("consulting.reference.bind")
        .map_err(|e| DbError::CodeIssuance(e.to_string()))?;
    let event = AuditEvent::new(Some(actor.user_id), action, "consulting_reference_binding", id.to_string(),
        context.trace, OffsetDateTime::now_utc()).with_org(org).with_request_context(context.request)
        .with_snapshots(None, Some(serde_json::json!({"source_kind":input.kind,"source_id":input.source_id,"source_version":input.source_version})));
    Ok(((id, true), vec![event]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use console_kernel_core::BranchScope;
    use console_platform_authz::access::{NodeKind, ScopeGrant};
    use console_platform_authz::{EffectiveFeatureGrant, PermissionLevel, Role};

    #[test]
    fn source_lookup_requires_both_consulting_write_and_the_selected_source_grant() {
        let org = OrgId::new();
        let mut actor = Principal::new(UserId::new(), org, [Role::Member].into(), BranchScope::All);
        actor.scope_grants.push(ScopeGrant {
            feature: Feature::ConsultingManage,
            kind: NodeKind::Tenant,
            id: *org.as_uuid(),
        });
        assert!(SourceKind::Evidence.require_source(&actor).is_err());
        let grant = EffectiveFeatureGrant::new(
            Feature::EvidenceAttach,
            PermissionLevel::Allow,
            BranchScope::All,
        );
        let mut reviewer = actor.with_effective_feature_grants(vec![grant]);
        assert!(SourceKind::Evidence.require_source(&reviewer).is_ok());
        for kind in [
            SourceKind::Document,
            SourceKind::KpiDefinition,
            SourceKind::OntologyInstance,
        ] {
            assert!(kind.require_source(&reviewer).is_err());
        }
        reviewer.scope_grants.clear();
        assert!(SourceKind::Evidence.require_source(&reviewer).is_err());
    }
}
