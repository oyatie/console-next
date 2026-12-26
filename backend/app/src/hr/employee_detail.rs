// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_orgchange_adapter_postgres::PgOrgChangeStore;

/// `GET /api/v1/employees/{id}`: the profile, with the department path the caller may read.
pub(super) async fn get_employee_detail(
    State(state): State<HrState>,
    Extension(principal): Extension<Principal>,
    Path(employee_id): Path<Uuid>,
) -> Result<Json<EmployeeDetailResponse>, HrApiError> {
    let mut detail = state
        .hr
        .employee_detail(principal.clone(), employee_id)
        .await?;
    if let Some(unit) = detail.employee.org_unit_id {
        let units = PgOrgChangeStore::new(state.pool.clone());
        detail.org_unit_path = console_orgchange_rest::unit_path(&units, &principal, unit)
            .await
            .map_err(|e| HrError::from_kernel(KernelError::new(e.kind(), e.message())))?;
    }
    Ok(Json(detail))
}
