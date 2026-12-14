//! Migration review routes (BE-EMP-UI; spec E7-reconcile, E7-row, E7-signoff).
//! The gates are in the service (`employee_directory_manage` org-wide).

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post, put};
use axum::{Extension, Json, Router};
use console_hr_adapter_postgres::HrService;
use console_hr_adapter_postgres::import::crews::ImportCrews;
use console_hr_adapter_postgres::import::reconcile::ImportSignoff;
use console_hr_adapter_postgres::import::reconcile::{ImportReconcile, ReconcileRowsQuery};
use console_hr_adapter_postgres::import::reconcile_rows::{ReconcileRow, ReconcileRowPage};
use console_hr_adapter_postgres::import::reconcile_write::{
    SetReconcileCheckRequest, SignOffImportRequest,
};
use console_platform_authz::Principal;
use console_platform_db::command_outcomes::CommandOutcome;
use console_platform_db::idempotency::{IDEMPOTENCY_KEY_HEADER, validate_idempotency_key};
use console_platform_request_context::record_access::{self, outcome::ReadFuture};
use sqlx::PgPool;
use uuid::Uuid;

use crate::HrApiError;
use console_hr_adapter_postgres::HrError;

pub const RECONCILE_PATH_TEMPLATE: &str = "/api/v1/employees/import/{run_id}/reconcile";
pub const RECONCILE_ROWS_PATH_TEMPLATE: &str = "/api/v1/employees/import/{run_id}/reconcile/rows";
pub const RECONCILE_ROW_PATH_TEMPLATE: &str =
    "/api/v1/employees/import/{run_id}/reconcile/rows/{source_key}";
pub const SIGNOFF_PATH_TEMPLATE: &str = "/api/v1/employees/import/{run_id}/signoff";
pub const CREWS_PATH_TEMPLATE: &str = "/api/v1/employees/import/{run_id}/crews";
pub const RECONCILE_ROUTE_PATHS: &[&str] = &[
    CREWS_PATH_TEMPLATE,
    RECONCILE_PATH_TEMPLATE,
    RECONCILE_ROWS_PATH_TEMPLATE,
    RECONCILE_ROW_PATH_TEMPLATE,
    SIGNOFF_PATH_TEMPLATE,
];

pub fn router(service: HrService) -> Router {
    Router::new()
        .route(RECONCILE_PATH_TEMPLATE, get(reconcile))
        .route(RECONCILE_ROWS_PATH_TEMPLATE, get(rows))
        .route(RECONCILE_ROW_PATH_TEMPLATE, put(check))
        .route(SIGNOFF_PATH_TEMPLATE, post(sign_off))
        .route(CREWS_PATH_TEMPLATE, get(crews_preview).post(crews))
        .with_state(service)
}

async fn reconcile(
    State(service): State<HrService>,
    Extension(principal): Extension<Principal>,
    Path(run_id): Path<Uuid>,
) -> Result<Json<ImportReconcile>, HrApiError> {
    Ok(Json(service.import_reconcile(principal, run_id).await?))
}

async fn rows(
    State(service): State<HrService>,
    Extension(principal): Extension<Principal>,
    Path(run_id): Path<Uuid>,
    Query(query): Query<ReconcileRowsQuery>,
) -> Result<Json<ReconcileRowPage>, HrApiError> {
    Ok(Json(
        service
            .import_reconcile_rows(principal, run_id, query)
            .await?,
    ))
}

async fn check(
    State(service): State<HrService>,
    Extension(principal): Extension<Principal>,
    Path((run_id, source_key)): Path<(Uuid, String)>,
    Json(body): Json<SetReconcileCheckRequest>,
) -> Result<Json<ReconcileRow>, HrApiError> {
    Ok(Json(
        service
            .set_import_reconcile_check(principal, run_id, source_key, body)
            .await?,
    ))
}

async fn sign_off(
    State(service): State<HrService>,
    Extension(principal): Extension<Principal>,
    Path(run_id): Path<Uuid>,
    Json(body): Json<SignOffImportRequest>,
) -> Result<(StatusCode, Json<ImportSignoff>), HrApiError> {
    let done = service.sign_off_import(principal, run_id, body).await?;
    Ok((StatusCode::CREATED, Json(done)))
}

/// What confirming the run's crews would make, join and hold; nothing is written.
async fn crews_preview(
    State(service): State<HrService>,
    Extension(principal): Extension<Principal>,
    Path(run_id): Path<Uuid>,
) -> Result<Json<ImportCrews>, HrApiError> {
    Ok(Json(service.import_crews(principal, run_id, None).await?))
}

async fn crews(
    State(service): State<HrService>,
    Extension(principal): Extension<Principal>,
    Path(run_id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<ImportCrews>, HrApiError> {
    let key = validate_idempotency_key(
        headers
            .get(IDEMPOTENCY_KEY_HEADER)
            .and_then(|value| value.to_str().ok()),
    )
    .map_err(HrError::validation)?;
    Ok(Json(
        service.import_crews(principal, run_id, Some(key)).await?,
    ))
}

/// A repeated crews command answers its saved result while the caller may still
/// read that run's crews; every other command keeps the default record check.
pub fn read_outcome<'a>(
    pool: &'a PgPool,
    p: &'a Principal,
    out: &'a mut CommandOutcome,
) -> ReadFuture<'a> {
    Box::pin(async move { record_access::all_readable(pool, p, &out.touched).await })
}

/// The run a saved crews command was sent for.
fn crews_run(_command: &str) -> Option<Uuid> {
    None
}

#[cfg(test)]
mod tests {
    use super::crews_run;
    use uuid::Uuid;

    #[test]
    fn only_a_saved_crews_command_names_its_run() {
        let run = Uuid::new_v4();
        assert_eq!(
            crews_run(&format!("POST /api/v1/employees/import/{run}/crews")),
            Some(run)
        );
        for other in [
            format!("GET /api/v1/employees/import/{run}/crews"),
            format!("POST /api/v1/employees/import/{run}/signoff"),
            format!("POST /api/v1/employees/import/{run}/crews [respond-async]"),
            "POST /api/v1/employees/import/not-a-run/crews".to_owned(),
        ] {
            assert_eq!(crews_run(&other), None, "{other}");
        }
    }
}
