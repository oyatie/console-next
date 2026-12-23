// SPDX-License-Identifier: LicenseRef-Proprietary
//! The placement door decides `employee_directory_manage` on the person and the place itself, as
//! registration and transfers do, whatever other grants widen the caller's entity reach.
use axum::http::HeaderMap;
use console_entity_application::{Actor, Target};
use console_entity_domain::Refusal;
use console_hr_adapter_postgres::HrError;
use console_hr_adapter_postgres::authz::{Tier, authorize_hr_person_in, authorize_hr_place};
use console_kernel_core::ErrorKind;
use console_platform_authz::Feature;
use console_platform_db::with_org_conn;
use uuid::Uuid;

use super::{Need, Result, read_gate, with_key};
use crate::EntityRestState;
use crate::error::RestError;

/// A placement writer must hold `employee_directory_manage` over both the person and the place,
/// decided as registration and transfers decide them, whatever other grants widen its reach. An
/// unknown person or place reads as one outside the scope.
pub(crate) async fn placement_writer(
    s: &EntityRestState,
    headers: &HeaderMap,
    employee: Uuid,
    entity: Option<Uuid>,
    workplace: Option<Uuid>,
) -> Result<Actor> {
    let (actor, _, gate) = read_gate(s, headers, Need::People, Target::Tenant).await?;
    let principal = gate.principal;
    let feature = Feature::EmployeeDirectoryManage;
    with_org_conn::<_, _, HrError>(s.store.pool(), actor.org, move |tx| {
        Box::pin(async move {
            authorize_hr_person_in(tx, &principal, feature, employee, Tier::Branch).await?;
            authorize_hr_place(tx, &principal, feature, (entity, workplace, None)).await
        })
    })
    .await
    .map_err(hr_refusal)?;
    with_key(actor, headers)
}

/// An HR refusal in this face's envelope.
fn hr_refusal(e: HrError) -> RestError {
    let kind = match e.status.as_u16() {
        403 => ErrorKind::Forbidden,
        404 => ErrorKind::NotFound,
        409 => ErrorKind::Conflict,
        422 => ErrorKind::Validation,
        _ => ErrorKind::Internal,
    };
    if kind == ErrorKind::Internal {
        tracing::error!(code = e.code, error = %e.message, "placement scope check fault");
        return Refusal::new(kind, "internal", "internal server error").into();
    }
    Refusal::new(kind, e.code, e.message).into()
}
