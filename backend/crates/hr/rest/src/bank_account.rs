// SPDX-License-Identifier: LicenseRef-Proprietary
//! An employee's salary bank account as HR reads and writes it: masked by default, the full
//! number only through the governed reveal (`POST /api/v1/employees/{id}/reveal`,
//! `field: BANK_ACCOUNT`).

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use console_hr_adapter_postgres::bank_account::{
    BankAccountInput, BankAccountRead, BankAccountStatus, SecondConfirm,
};
use console_hr_adapter_postgres::{HrError, HrService};
use console_kernel_core::KernelError;
use console_platform_auth::PasskeyService;
use console_platform_authz::Principal;
use uuid::Uuid;

use crate::HrApiError;

pub const BANK_ACCOUNT_PATH: &str = "/api/v1/employees/{id}/bank-account";
pub const BANK_ACCOUNT_CONFIRM_PATH: &str = "/api/v1/employees/{id}/bank-account/confirm";

#[derive(Clone)]
struct BankState {
    hr: HrService,
    passkeys: Option<PasskeyService>,
}

pub fn router(hr: HrService, passkeys: Option<PasskeyService>) -> Router {
    Router::new()
        .route(BANK_ACCOUNT_PATH, get(status).put(record))
        .route(BANK_ACCOUNT_CONFIRM_PATH, post(confirm))
        .with_state(BankState { hr, passkeys })
}

type NoStore = [(axum::http::header::HeaderName, &'static str); 1];
const NO_STORE: NoStore = [(axum::http::header::CACHE_CONTROL, "private, no-store")];

async fn status(
    State(BankState { hr, .. }): State<BankState>,
    Extension(principal): Extension<Principal>,
    Path(id): Path<Uuid>,
) -> Result<(NoStore, Json<BankAccountRead>), HrApiError> {
    Ok((NO_STORE, Json(hr.bank_account_read(principal, id).await?)))
}

async fn record(
    State(s): State<BankState>,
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
        Json(
            s.hr.record_bank_account(principal, id, body, s.passkeys.as_ref())
                .await?,
        ),
    ))
}

async fn confirm(
    State(s): State<BankState>,
    Extension(principal): Extension<Principal>,
    Path(id): Path<Uuid>,
    body: Result<Json<SecondConfirm>, JsonRejection>,
) -> Result<(NoStore, Json<BankAccountStatus>), HrApiError> {
    let Json(body) = body.map_err(|_| {
        HrError::from_kernel(
            KernelError::validation("the confirmation is invalid")
                .with_code("bank_account_invalid"),
        )
    })?;
    let status =
        s.hr.confirm_bank_account(principal, id, body, s.passkeys.as_ref());
    Ok((NO_STORE, Json(status.await?)))
}
