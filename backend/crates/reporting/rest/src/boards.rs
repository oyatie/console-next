// SPDX-License-Identifier: LicenseRef-Proprietary
use super::routes::enrolled;
use super::*;

pub const KPI_PATH: &str = "/api/v1/kpi";
pub const WORK_DIARY_PATH: &str = "/api/v1/reporting/work-diary";
pub const WORK_DIARY_CONFIRM_PATH: &str = "/api/v1/reporting/work-diary/confirm";
pub const BOARDS: &[&str] = &[KPI_PATH, WORK_DIARY_PATH, WORK_DIARY_CONFIRM_PATH];

pub fn boards_router(state: KpiRestState) -> Router {
    let boards = Router::new()
        .route(KPI_PATH, get(get_kpis))
        .route(
            WORK_DIARY_PATH,
            get(get_work_diary).put(super::update_work_diary),
        )
        .route(WORK_DIARY_CONFIRM_PATH, post(confirm_work_diary));
    enrolled(boards, state)
}
