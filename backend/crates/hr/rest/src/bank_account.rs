// SPDX-License-Identifier: LicenseRef-Proprietary
//! An employee's salary bank account as HR reads and writes it: masked by default, the full
//! number only through the governed reveal (`POST /api/v1/employees/{id}/reveal`,
//! `field: BANK_ACCOUNT`).

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::routing::get;
use axum::{Extension, Json, Router};
use console_hr_adapter_postgres::bank_account::{BankAccountInput, BankAccountStatus};
use console_hr_adapter_postgres::{HrError, HrService};
use console_kernel_core::KernelError;
use console_platform_authz::Principal;
use uuid::Uuid;

use crate::HrApiError;

pub const BANK_ACCOUNT_PATH: &str = "/api/v1/employees/{id}/bank-account";

pub fn router(hr: HrService) -> Router {
    Router::new()
        .route(BANK_ACCOUNT_PATH, get(status).put(record))
        .with_state(hr)
}

type NoStore = [(axum::http::header::HeaderName, &'static str); 1];
const NO_STORE: NoStore = [(axum::http::header::CACHE_CONTROL, "private, no-store")];

async fn status(
    State(hr): State<HrService>,
    Extension(principal): Extension<Principal>,
    Path(id): Path<Uuid>,
) -> Result<(NoStore, Json<BankAccountStatus>), HrApiError> {
    Ok((NO_STORE, Json(hr.bank_account_status(principal, id).await?)))
}

async fn record(
    State(hr): State<HrService>,
    Extension(principal): Extension<Principal>,
    Path(id): Path<Uuid>,
    body: Result<Json<BankAccountInput>, JsonRejection>,
) -> Result<(NoStore, Json<BankAccountStatus>), HrApiError> {
    // The framework's rejection can quote the body, and so the number: never return it.
    let Json(body) = body.map_err(|_| {
        HrError::from_kernel(
            KernelError::validation("the salary account is invalid")
                .with_code("bank_account_invalid"),
        )
    })?;
    Ok((
        NO_STORE,
        Json(hr.record_bank_account(principal, id, body).await?),
    ))
}
