// SPDX-License-Identifier: LicenseRef-Proprietary
//! The host prepares and applies the reviewed operation. HTTP never accepts source rows.
use crate::{PlatformError, PlatformRestState};
use axum::{
    Extension, Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
};
use console_kernel_core::{AuditAction, AuditEvent, OrgId, TraceContext};
use console_platform_auth::MobilePasskeyStepUpEnvelope;
use console_platform_authz::{PlatformFeature, PlatformPrincipal};
use console_platform_db::insert_audit_event;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use time::{Date, OffsetDateTime, format_description::well_known::Iso8601};
use uuid::Uuid;

pub(crate) fn routes(router: Router<PlatformRestState>) -> Router<PlatformRestState> {
    router
        .route(crate::PLATFORM_CLOCK_RECOVERY_PATH, get(preview).post(open))
        .route(crate::PLATFORM_CLOCK_RECOVERY_APPROVE_PATH, post(approve))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenRecovery {
    employee_id: Uuid,
    work_date: String,
    step_up: MobilePasskeyStepUpEnvelope,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApproveRecovery {
    review_hash: String,
    step_up: MobilePasskeyStepUpEnvelope,
}

enum Decision {
    Open(OpenRecovery),
    Approve(ApproveRecovery),
}

fn authority(p: &PlatformPrincipal, org: Uuid) -> Result<(), PlatformError> {
    if org == *OrgId::platform().as_uuid() {
        return Err(PlatformError::validation("tenant required"));
    }
    if p.has_feature(PlatformFeature::ClockRecovery) {
        Ok(())
    } else {
        Err(PlatformError::forbidden(
            "operator recovery authority required",
        ))
    }
}

fn conflict() -> PlatformError {
    PlatformError::new(
        StatusCode::CONFLICT,
        "clock_recovery_refused",
        "clock recovery is unavailable or the review has changed",
    )
}

async fn arm(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org: Uuid,
) -> Result<(), PlatformError> {
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(org.to_string())
        .execute(tx.as_mut())
        .await
        .map_err(|_| conflict())?;
    Ok(())
}

async fn preview(
    State(state): State<PlatformRestState>,
    Extension(p): Extension<PlatformPrincipal>,
    Path((org, id)): Path<(Uuid, Uuid)>,
) -> Result<Json<Value>, PlatformError> {
    authority(&p, org)?;
    let mut tx = state.pool.begin().await.map_err(|_| conflict())?;
    // Organizations are visible only under their own tenant policy.
    arm(&mut tx, org).await?;
    sqlx::query("SELECT 1 FROM organizations WHERE id=$1 AND status='ACTIVE'")
        .bind(org)
        .fetch_one(tx.as_mut())
        .await
        .map_err(|_| conflict())?;
    arm(&mut tx, *OrgId::platform().as_uuid()).await?;
    let counts: Value = sqlx::query_scalar(
        "SELECT jsonb_build_object('missing_events',missing_events,
        'material_refs',missing_events,'preview_lines',preview_lines,'review_hash',review_hash,'approved',approved_at IS NOT NULL,
        'applied',applied_at IS NOT NULL,'invalidated_lines',invalidated_lines)
        FROM clock_recovery_requests r WHERE target_org_id=$1 AND id=$2 AND employee_id IS NOT NULL
          AND EXISTS (SELECT FROM clock_recovery_grants g
            JOIN auth_webauthn_credentials c ON c.id=g.credential_row_id AND c.org_id=g.org_id AND c.user_id=g.user_id
            WHERE g.user_id=$3 AND g.expires_at>clock_timestamp())
          AND opened_at>clock_timestamp()-interval '24 hours'
          AND (approved_at IS NULL OR applied_at IS NOT NULL OR approved_at>clock_timestamp()-interval '15 minutes')",
    )
    .bind(org)
    .bind(id)
    .bind(p.user_id.as_uuid())
    .fetch_one(tx.as_mut())
    .await
    .map_err(|_| conflict())?;
    Ok(Json(counts))
}

async fn open(
    State(state): State<PlatformRestState>,
    Extension(p): Extension<PlatformPrincipal>,
    Path((org, id)): Path<(Uuid, Uuid)>,
    Json(body): Json<OpenRecovery>,
) -> Result<StatusCode, PlatformError> {
    decide(state, p, org, id, Decision::Open(body)).await
}

async fn approve(
    State(state): State<PlatformRestState>,
    Extension(p): Extension<PlatformPrincipal>,
    Path((org, id)): Path<(Uuid, Uuid)>,
    Json(body): Json<ApproveRecovery>,
) -> Result<StatusCode, PlatformError> {
    decide(state, p, org, id, Decision::Approve(body)).await
}

async fn decide(
    state: PlatformRestState,
    p: PlatformPrincipal,
    org: Uuid,
    id: Uuid,
    body: Decision,
) -> Result<StatusCode, PlatformError> {
    authority(&p, org)?;
    let (action, binding, step_up, scope, review) = match body {
        Decision::Open(OpenRecovery {
            employee_id,
            work_date,
            step_up,
        }) => {
            let date = Date::parse(&work_date, &Iso8601::DATE)
                .map_err(|_| PlatformError::validation("invalid work date"))?;
            (
                "open",
                format!("open:{employee_id}:{date}"),
                step_up,
                Some((employee_id, date)),
                None,
            )
        }
        Decision::Approve(ApproveRecovery {
            review_hash,
            step_up,
        }) => {
            if review_hash.len() != 64
                || !review_hash
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return Err(PlatformError::validation("invalid review hash"));
            }
            (
                "approve",
                format!("approve:{review_hash}"),
                step_up,
                None,
                Some(review_hash),
            )
        }
    };
    let hash = Sha256::digest(format!("clock_recovery:{org}:{id}:{binding}"))
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let (mut tx, proof) = crate::step_up::require_bound_operator_step_up(
        &state,
        p.user_id,
        OrgId::platform(),
        id,
        hash,
        Some(step_up),
    )
    .await?;
    arm(&mut tx, *OrgId::platform().as_uuid()).await?;
    let result = if let Some((employee, date)) = scope {
        sqlx::query("INSERT INTO clock_recovery_requests(id,target_org_id,requested_by,open_assertion,employee_id,work_date)
            VALUES($1,$2,$3,$4,$5,$6)").bind(id).bind(org).bind(p.user_id.as_uuid()).bind(proof).bind(employee).bind(date)
            .execute(tx.as_mut()).await
    } else {
        sqlx::query("UPDATE clock_recovery_requests SET approved_by=$3,approve_assertion=$4
            WHERE id=$1 AND target_org_id=$2 AND requested_by<>$3 AND approved_at IS NULL AND review_hash=$5")
            .bind(id).bind(org).bind(p.user_id.as_uuid()).bind(proof).bind(&review).execute(tx.as_mut()).await
    };
    if result.map_err(|_| conflict())?.rows_affected() != 1 {
        return Err(conflict());
    }
    let event = AuditEvent::new(
        Some(p.user_id),
        AuditAction::new(format!("platform.clock_recovery.{action}")).map_err(|_| conflict())?,
        "clock_recovery_request",
        id.to_string(),
        TraceContext::generate(),
        OffsetDateTime::now_utc(),
    )
    .with_org(OrgId::platform())
    .with_snapshots(
        None,
        Some(json!({"target_org_id":org,"assertion":proof,"review_hash":review})),
    );
    insert_audit_event(&mut tx, &event)
        .await
        .map_err(|_| conflict())?;
    tx.commit().await.map_err(|_| conflict())?;
    Ok(StatusCode::NO_CONTENT)
}

/// Delete the requests that were not applied within their 24 hours; their audit
/// history stays. Returns how many went.
pub async fn purge_expired_clock_recovery(pool: &sqlx::PgPool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT purge_expired_clock_recovery_requests()")
        // rls-arming: ok the SECURITY DEFINER purge arms the platform partition it deletes from.
        .fetch_one(pool)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use console_kernel_core::UserId;

    #[test]
    fn restricted_operators_need_explicit_clock_recovery_authority() {
        let tenant = Uuid::new_v4();
        let operator = |features: &[&str]| -> PlatformPrincipal {
            serde_json::from_value(json!({"user_id":UserId::new(),"features":features}))
                .expect("restricted platform operator")
        };
        assert!(authority(&operator(&[]), tenant).is_err());
        assert!(authority(&operator(&["operator_manage"]), tenant).is_err());
        assert!(authority(&operator(&["tenant_create", "tenant_manage"]), tenant).is_err());
        let authorized = operator(&["clock_recovery"]);
        assert!(authority(&authorized, tenant).is_ok());
        assert!(authority(&authorized, *OrgId::platform().as_uuid()).is_err());
    }
}
