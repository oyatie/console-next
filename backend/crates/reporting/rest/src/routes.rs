// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_platform_request_context::{tenant_module::TenantModule, with_request_context};

pub const OPS_SUMMARY_PATH: &str = "/api/v1/ops/summary";
pub const DAILY_STATUS_EXPORT_PATH: &str = "/api/v1/exports/daily-status";
pub const WORK_DIARY_EXPORT_PATH: &str = "/api/v1/exports/work-diary";
pub const KPI_EXPORT_PATH: &str = "/api/v1/exports/kpi";
pub const EXTENDED_REPORT_PATHS: &[&str] = &[
    OPS_SUMMARY_PATH,
    DAILY_STATUS_EXPORT_PATH,
    WORK_DIARY_EXPORT_PATH,
    KPI_EXPORT_PATH,
];

pub(super) fn enrolled(router: Router<KpiRestState>, state: KpiRestState) -> Router {
    let pool = state.repository.pool().clone();
    let verifier = state.jwt_verifier.clone();
    with_request_context(router.with_state(state), verifier, pool)
        .layer(axum::Extension(TenantModule::Reporting))
}

pub fn router(state: KpiRestState) -> Router {
    let report_exports = Router::new()
        .route(WORK_DIARY_EXPORT_PATH, get(get_work_diary_export))
        .route(KPI_EXPORT_PATH, get(get_kpi_export));
    let ops = Router::new()
        .route(OPS_SUMMARY_PATH, get(get_ops_summary))
        .route(DAILY_STATUS_EXPORT_PATH, get(get_daily_status_export))
        .with_state(state.clone());
    with_request_context(
        ops,
        state.jwt_verifier.clone(),
        state.repository.pool().clone(),
    )
    .merge(enrolled(report_exports, state.clone()))
    .merge(boards_router(state))
}
