//! App-level audit log and audit-chain attestation endpoints.

mod context;
pub(crate) mod export;
mod export_format;
mod export_query;

pub use export::AUDIT_EXPORT_ROUTE_PATH;

use crate::error::AppError;
use crate::http::error::ApiError;
use crate::state::AppState;
use crate::state::DatabaseDependency;
use crate::telemetry::current_trace_context;
use axum::Json;
use axum::extract::{Extension, Query, State};
use console_kernel_core::{AuditAction, AuditEvent, BranchId, BranchScope, KernelError, Timestamp};
use console_platform_audit_chain::{ChainReport, SealConfig, verify_org_chain};
use console_platform_authz::{
    Action, AuthorizationResource, Feature, Principal, authorize_org_wide, cedar_pbac,
};
use console_platform_db::with_audit;
use serde::{Deserialize, Serialize};
use sqlx::{Postgres, QueryBuilder};
use tracing::Instrument;

const DEFAULT_AUDIT_LIMIT: i64 = 50;
const MAX_AUDIT_LIMIT: i64 = 200;

pub const AUDIT_ROUTE_PATH: &str = "/api/audit";
pub const AUDIT_ATTESTATION_ROUTE_PATH: &str = "/api/v1/audit/attestation";
pub const AUDIT_ROUTE_PATHS: &[&str] = &[
    AUDIT_ROUTE_PATH,
    AUDIT_ATTESTATION_ROUTE_PATH,
    AUDIT_EXPORT_ROUTE_PATH,
];

#[derive(Debug, Deserialize, Clone)]
pub(crate) struct AuditQuery {
    limit: Option<i64>,
    offset: Option<i64>,
    target_type: Option<String>,
    target_id: Option<String>,
    actor: Option<uuid::Uuid>,
    trace_id: Option<String>,
}

#[derive(Debug, Clone)]
struct NormalizedAuditQuery {
    limit: i64,
    offset: i64,
    target_type: Option<String>,
    target_id: Option<String>,
    actor: Option<uuid::Uuid>,
    trace_id: Option<String>,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
struct AuditRecord {
    id: uuid::Uuid,
    actor: Option<uuid::Uuid>,
    action: String,
    target_type: String,
    target_id: String,
    branch_id: Option<uuid::Uuid>,
    before_snap: Option<serde_json::Value>,
    after_snap: Option<serde_json::Value>,
    #[serde(flatten)]
    #[sqlx(flatten)]
    context: context::AuditRecordContext,
    #[serde(with = "console_kernel_core::timestamp")]
    occurred_at: time::OffsetDateTime,
}

#[derive(Debug, Serialize)]
pub(crate) struct AuditPage {
    items: Vec<AuditRecord>,
    limit: i64,
    offset: i64,
}

pub(crate) async fn audit_log(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
    Query(query): Query<AuditQuery>,
) -> Result<Json<AuditPage>, ApiError> {
    let pool = match &state.database {
        DatabaseDependency::Postgres(pool) => pool,
        DatabaseDependency::NotConfigured => {
            return Err(ApiError::service_unavailable(
                "database is not configured for audit access",
            ));
        }
    };
    authorize_audit_read(&principal)?;
    let query = normalize_audit_query(query)?;
    let row_scope = AuditRowScope::from_principal(&principal);
    let audit_event = audit_read_event(&principal, row_scope.audit_event_branch())?;
    let limit = query.limit;
    let offset = query.offset;

    let items = with_audit::<_, Vec<AuditRecord>, AppError>(pool, audit_event, |tx| {
        Box::pin(async move {
            fetch_audit_records(tx.as_mut(), row_scope, query)
                .await
                .map_err(AppError::Database)
        })
    })
    .await
    .map_err(ApiError::from_app)?;

    Ok(Json(AuditPage {
        items,
        limit,
        offset,
    }))
}

/// L20 audit-chain PR-2: read-only attestation for the caller's tenant.
/// Recomputes and compares the org's sealed hash chain (`verify_org_chain`,
/// charter §5.3) and returns the verdict — never mutates. Unlike `/api/audit`,
/// which can safely branch-filter rows for a branch-scoped ADMIN, this endpoint
/// verifies the whole tenant chain. Require org-wide `AuditLogRead` so the
/// attestation surface cannot widen branch-scoped audit visibility. For
/// `AuditLogRead` today, built-in org-wide authority is SUPER_ADMIN; a
/// branch-scoped or branch-omitted ADMIN token must not pass this gate.
///
/// Cost note: `verify_org_chain` re-derives every seal's batch from its full
/// `audit_events` range — a FULL-CHAIN re-verify, not an incremental one, so
/// wall time scales with the org's total sealed audit history. Bounded today
/// by (a) org-wide built-in callers (SUPER_ADMIN for `AuditLogRead`), so
/// callers are trusted and infrequent, (b) the app-wide request timeout, and
/// (c) console_rt's 30s `statement_timeout` (migration 0112) capping any single DB
/// pass. A head-N-seals or cached-verdict endpoint variant for orgs with a long
/// history is a PR-3 item (charter F1 anchor), not built here.
pub(crate) async fn audit_attestation(
    State(state): State<AppState>,
    Extension(principal): Extension<Principal>,
) -> Result<Json<ChainReport>, ApiError> {
    let pool = match &state.database {
        DatabaseDependency::Postgres(pool) => pool,
        DatabaseDependency::NotConfigured => {
            return Err(ApiError::service_unavailable(
                "database is not configured for audit access",
            ));
        }
    };
    authorize_audit_attestation(&principal)?;

    // Shared throwaway signer is correct here: `verify` reconstructs the
    // public key from each seal's OWN stored `key_ref`; this object is not the
    // trust root, just the implementation that performs verification. The
    // context-selected external signer/key-custody adapter will verify the same
    // way (key material keyed off the stored `key_ref`).
    let signer = state.audit_attestation_signer.clone();

    let report = verify_org_chain(
        pool,
        principal.org_id,
        &signer,
        time::OffsetDateTime::now_utc(),
        &SealConfig::default(),
    )
    .await
    .map_err(|err| {
        tracing::error!(error = %err, "audit-chain attestation verify failed");
        ApiError::internal("attestation verification failed")
    })?;

    Ok(Json(report))
}

/// `GET /api/audit` evaluates Cedar for `Feature::AuditLogRead` while `fetch_audit_records`
/// confines returned rows to the caller's live `branch_scope`. (Its sibling
/// `authorize_audit_attestation` remains strictly org-wide; see its doc comment.)
fn authorize_audit_read(principal: &Principal) -> Result<(), ApiError> {
    if let Some(support) = &principal.support {
        return cedar_pbac::actions::support_session::require_feature(
            Feature::AuditLogRead,
            &support.session_id.to_string(),
            &principal.org_id.to_string(),
            support.feature_facts(Feature::AuditLogRead),
        )
        .map_err(|code| {
            ApiError::from_kernel(
                KernelError::forbidden("support scope refuses this action").with_code(code),
            )
        });
    }
    let resource = AuthorizationResource::branchless(principal.org_id, "audit_log");
    let facts =
        cedar_pbac::actions::audit_log_read::decision_facts(principal, Timestamp::now_utc());
    cedar_pbac::enforce::enforce_action(principal, Feature::AuditLogRead, resource, &facts)
        .map_err(ApiError::from_kernel)
}

fn authorize_audit_attestation(principal: &Principal) -> Result<(), ApiError> {
    // Whole-tenant attestation is intentionally stricter than branch-filtered
    // `/api/audit`: built-in ADMIN is operational/branch authority, not an
    // org-wide evidentiary attestation authority. `authorize_org_wide` first
    // requires all-branch scope, then applies the feature matrix; for
    // `AuditLogRead` that means built-in SUPER_ADMIN today, while still
    // preserving the custom-grant path for future policy-managed org-wide
    // AuditLogRead.
    authorize_org_wide(principal, Action::new(Feature::AuditLogRead)).map_err(ApiError::from_kernel)
}

fn normalize_audit_query(query: AuditQuery) -> Result<NormalizedAuditQuery, ApiError> {
    let limit = query.limit.unwrap_or(DEFAULT_AUDIT_LIMIT);
    if !(1..=MAX_AUDIT_LIMIT).contains(&limit) {
        return Err(ApiError::validation(format!(
            "limit must be between 1 and {MAX_AUDIT_LIMIT}"
        )));
    }
    let offset = query.offset.unwrap_or(0);
    if offset < 0 {
        return Err(ApiError::validation("offset must be non-negative"));
    }
    let target_type = query
        .target_type
        .map(|target_type| target_type.trim().to_owned())
        .filter(|target_type| !target_type.is_empty());
    let target_id = query
        .target_id
        .map(|target_id| target_id.trim().to_owned())
        .filter(|target_id| !target_id.is_empty());
    let trace_id = query
        .trace_id
        .map(|trace_id| trace_id.trim().to_owned())
        .filter(|trace_id| !trace_id.is_empty());

    Ok(NormalizedAuditQuery {
        limit,
        offset,
        target_type,
        target_id,
        actor: query.actor,
        trace_id,
    })
}

fn audit_read_event(
    principal: &Principal,
    branch_id: Option<BranchId>,
) -> Result<AuditEvent, ApiError> {
    let event = AuditEvent::new(
        Some(principal.user_id),
        AuditAction::new("audit.read").map_err(ApiError::from_kernel)?,
        "audit_log",
        "query",
        current_trace_context(),
        time::OffsetDateTime::now_utc(),
    )
    // Arm `app.current_org` for the FORCE-RLS read: `with_audit` binds the GUC
    // from `event.org_id`, so without this the `audit_events` SELECT runs with
    // an unset GUC and RLS fails closed (zero rows) as the `console_rt` role. Also
    // stamps the `audit.read` row with the caller's org instead of NULL.
    .with_org(principal.org_id);
    Ok(match branch_id {
        Some(branch_id) => event.with_branch(branch_id),
        None => event,
    })
}

#[derive(Clone, Debug)]
pub(super) enum AuditRowScope {
    All,
    Branches(Vec<uuid::Uuid>),
}

impl AuditRowScope {
    pub(super) fn from_principal(principal: &Principal) -> Self {
        match &principal.branch_scope {
            BranchScope::All => Self::All,
            BranchScope::Branches(branches) => {
                Self::Branches(branches.iter().map(|branch| *branch.as_uuid()).collect())
            }
        }
    }

    pub(super) fn audit_event_branch(&self) -> Option<BranchId> {
        match self {
            Self::All => None,
            // fabricated-branch: ok stamps the ACTOR's branch on an audit row; never reaches authorize
            Self::Branches(branches) => branches.first().copied().map(BranchId::from_uuid),
        }
    }

    pub(super) fn push_where_predicate(&self, builder: &mut QueryBuilder<Postgres>) {
        match self {
            Self::All => {
                builder.push("TRUE");
            }
            Self::Branches(branches) if branches.is_empty() => {
                builder.push("FALSE");
            }
            Self::Branches(branches) => {
                builder
                    .push("branch_id = ANY(")
                    .push_bind(branches.clone())
                    .push(")");
            }
        }
    }
}

async fn fetch_audit_records(
    conn: &mut sqlx::PgConnection,
    row_scope: AuditRowScope,
    query: NormalizedAuditQuery,
) -> Result<Vec<AuditRecord>, sqlx::Error> {
    let mut builder = QueryBuilder::<Postgres>::new(
        r#"
        SELECT
            id, actor, action, target_type, target_id, branch_id,
            before_snap,
            CASE WHEN action = 'access_log_review.start'
                 THEN after_snap - 'evidence' - 'evidence_header' - 'chunk_ends'
                 ELSE after_snap END AS after_snap,
            ip, user_agent, auth_method, device,
            classification_badges, anomaly, reason,
            source, change_mode, reason_code, audit_decision(setting_set, decision_snapshot) AS decision_snapshot, command_id,
            scope_ids, actor_kind, principal_type, session_id,
            outcome, actor_display, actor_employer, row_hash_version,
            actor_display IS NULL AND audit_actor_erased(actor) AS actor_erased, emptied_at,
            trace_id::text AS trace_id,
            span_id::text AS span_id, occurred_at
        FROM ordinary_audit_register
        WHERE
        "#,
    );

    row_scope.push_where_predicate(&mut builder);

    if let Some(target_type) = query.target_type {
        builder.push(" AND target_type = ").push_bind(target_type);
    }
    if let Some(target_id) = query.target_id {
        builder.push(" AND target_id = ").push_bind(target_id);
    }
    if let Some(actor) = query.actor {
        builder.push(" AND actor = ").push_bind(actor);
    }
    // `trace_id` is CHAR(32); cast to text so the bound String compares as
    // text=text (matching the SELECT projection) rather than bpchar padding.
    if let Some(trace_id) = query.trace_id {
        builder.push(" AND trace_id::text = ").push_bind(trace_id);
    }
    builder
        .push(" ORDER BY occurred_at DESC, id DESC LIMIT ")
        .push_bind(query.limit)
        .push(" OFFSET ")
        .push_bind(query.offset);

    builder
        .build_query_as::<AuditRecord>()
        .fetch_all(conn)
        .instrument(tracing::info_span!(
            "db.query",
            db_system = "postgresql",
            db_operation = "SELECT",
            db_statement = "SELECT audit_events",
        ))
        .await
}

#[cfg(test)]
#[cfg(not(feature = "test-postgres"))]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod audit_attestation_auth_tests {
    use std::collections::BTreeSet;

    use console_kernel_core::{BranchId, BranchScope, OrgId, UserId};
    use console_platform_authz::{
        EffectiveFeatureGrant, Feature, PermissionLevel, Principal, Role,
    };

    use super::{authorize_audit_attestation, authorize_audit_read};

    fn principal(role: Role, branch_scope: BranchScope) -> Principal {
        Principal::new(
            UserId::new(),
            OrgId::one(),
            BTreeSet::from([role]),
            branch_scope,
        )
    }

    #[test]
    fn audit_attestation_builtin_gate_allows_only_super_admin_for_audit_read() {
        assert!(
            authorize_audit_attestation(&principal(Role::Admin, BranchScope::All)).is_err(),
            "built-in ADMIN is not org-wide attestation authority even with all-branch scope"
        );
        assert!(
            authorize_audit_attestation(&principal(
                Role::Admin,
                BranchScope::single(BranchId::new())
            ))
            .is_err(),
            "branch-scoped ADMIN must not access a whole-tenant attestation"
        );
        assert!(
            authorize_audit_attestation(&principal(Role::SuperAdmin, BranchScope::All)).is_ok()
        );
        assert!(
            authorize_audit_attestation(&principal(Role::Executive, BranchScope::All)).is_err(),
            "EXECUTIVE has org-wide scope semantics, but not AuditLogRead matrix permission"
        );
    }

    #[test]
    fn audit_read_cedar_gate_allows_admin_and_super_admin_and_denies_others() {
        assert!(authorize_audit_read(&principal(Role::SuperAdmin, BranchScope::All)).is_ok());
        assert!(
            authorize_audit_read(&principal(
                Role::Admin,
                BranchScope::single(BranchId::new())
            ))
            .is_ok()
        );
        assert!(
            authorize_audit_read(&principal(
                Role::Admin,
                BranchScope::Branches(BTreeSet::new())
            ))
            .is_err(),
            "revoked branch membership with empty selection must be denied"
        );
        assert!(authorize_audit_read(&principal(Role::Member, BranchScope::All)).is_err());
        assert!(authorize_audit_read(&principal(Role::Mechanic, BranchScope::All)).is_err());
        assert!(authorize_audit_read(&principal(Role::Executive, BranchScope::All)).is_err());

        let branch_a = BranchId::new();
        let branch_b = BranchId::new();
        let granted_all =
            principal(Role::Member, BranchScope::All).with_effective_feature_grants(vec![
                EffectiveFeatureGrant::new(
                    Feature::AuditLogRead,
                    PermissionLevel::Allow,
                    BranchScope::All,
                ),
            ]);
        assert!(authorize_audit_read(&granted_all).is_ok());

        let granted_narrow = principal(
            Role::Member,
            BranchScope::Branches(BTreeSet::from([branch_a, branch_b])),
        )
        .with_effective_feature_grants(vec![EffectiveFeatureGrant::new(
            Feature::AuditLogRead,
            PermissionLevel::Allow,
            BranchScope::single(branch_a),
        )]);
        assert!(authorize_audit_read(&granted_narrow).is_err());

        let granted_covered = principal(Role::Member, BranchScope::single(branch_a))
            .with_effective_feature_grants(vec![EffectiveFeatureGrant::new(
                Feature::AuditLogRead,
                PermissionLevel::Allow,
                BranchScope::single(branch_a),
            )]);
        assert!(authorize_audit_read(&granted_covered).is_ok());
    }
}
