// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

pub const EQUIPMENT_CONSOLE_PATHS: &[&str] = &[
    FINANCIAL_RENTAL_QUOTES_COMPUTE_PATH,
    FINANCIAL_RENTAL_QUOTES_PATH,
    FINANCIAL_RENTAL_QUOTE_PATH_TEMPLATE,
    FINANCIAL_EQUIPMENT_COST_LEDGER_PATH_TEMPLATE,
    FINANCIAL_EQUIPMENT_LIFECYCLE_COST_PATH_TEMPLATE,
    FINANCIAL_EQUIPMENT_COST_LEDGER_MANUAL_PATH_TEMPLATE,
];

pub fn equipment_router(state: FinancialRestState) -> Router {
    let verifier = state.jwt_verifier.clone();
    let pool = state.store.pool().clone();
    let router = Router::new()
        .route(
            FINANCIAL_RENTAL_QUOTES_COMPUTE_PATH,
            post(super::compute_quote),
        )
        .route(
            FINANCIAL_RENTAL_QUOTES_PATH,
            post(super::create_rental_quote),
        )
        .route(
            FINANCIAL_RENTAL_QUOTE_PATH_TEMPLATE,
            get(super::get_rental_quote),
        )
        .route(
            FINANCIAL_EQUIPMENT_COST_LEDGER_PATH_TEMPLATE,
            get(super::list_cost_ledger),
        )
        .route(
            FINANCIAL_EQUIPMENT_LIFECYCLE_COST_PATH_TEMPLATE,
            get(super::get_lifecycle_cost),
        )
        .route(
            FINANCIAL_EQUIPMENT_COST_LEDGER_MANUAL_PATH_TEMPLATE,
            post(super::append_manual_cost_ledger),
        )
        .with_state(state);
    console_platform_request_context::with_request_context(router, verifier, pool).layer(
        axum::Extension(console_platform_request_context::tenant_module::TenantModule::Equipment),
    )
}
