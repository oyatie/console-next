// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

pub const EQUIPMENT_CONSOLE_PATHS: &[&str] = &[EQUIPMENT_LOOKUP_PATH, EQUIPMENT_AUTOCOMPLETE_PATH];

pub fn equipment_router(state: WorkOrderRestState) -> Router {
    let verifier = state.jwt_verifier.clone();
    let pool = state.store.pool().clone();
    let router = Router::new()
        .route(EQUIPMENT_LOOKUP_PATH, get(lookup_equipment))
        .route(EQUIPMENT_AUTOCOMPLETE_PATH, get(autocomplete_equipment))
        .with_state(state);
    console_platform_request_context::with_request_context(router, verifier, pool).layer(
        axum::Extension(console_platform_request_context::tenant_module::TenantModule::Equipment),
    )
}

async fn lookup_equipment(
    State(state): State<WorkOrderRestState>,
    headers: HeaderMap,
    Query(query): Query<EquipmentLookupQuery>,
) -> Result<Json<EquipmentLookupResponse>, RestError> {
    let mut principal = principal_from_headers(&state, &headers).await?;
    principal.branch_scope =
        console_platform_authz::equipment_read_scope(&principal).map_err(RestError::from_kernel)?;
    let management_no = normalize_management_no(&query.management_no)?;
    let org = current_org()
        .map_err(KernelError::from)
        .map_err(RestError::from_kernel)?;

    // 1. EXACT match first: a stored `10` and a stored `0010` are DIFFERENT
    //    equipment; an exact hit is always the unambiguous answer.
    let exact_rows = fetch_equipment_lookup_candidates(
        &state,
        *org.as_uuid(),
        &principal.branch_scope,
        management_no.clone(),
        true,
    )
    .await?;
    match exact_rows.as_slice() {
        [row] => return Ok(Json(equipment_lookup_from_row(row)?)),
        [] => {} // fall through to normalized fallback
        _ => {
            return Err(RestError::from_kernel(KernelError::conflict(
                "여러 장비의 관리번호가 같은 번호로 정규화됩니다. 앞자리 0을 포함한 정확한 관리번호를 입력하세요 \
                 (multiple equipment share this normalized management number — enter the exact management_no including any leading zeros)",
            )));
        }
    }

    // 2. Leading-zero-insensitive fallback: `42` typed resolves stored `0042`,
    //    but ONLY when exactly one row matches — never a silent "newest wins" guess.
    let norm_rows = fetch_equipment_lookup_candidates(
        &state,
        *org.as_uuid(),
        &principal.branch_scope,
        management_no,
        false,
    )
    .await?;
    match norm_rows.as_slice() {
        [row] => Ok(Json(equipment_lookup_from_row(row)?)),
        [] => Err(RestError::from_kernel(KernelError::not_found(
            "equipment was not found",
        ))),
        _ => Err(RestError::from_kernel(KernelError::conflict(
            "여러 장비의 관리번호가 같은 번호로 정규화됩니다. 앞자리 0을 포함한 정확한 관리번호를 입력하세요 \
             (multiple equipment share this normalized management number — enter the exact management_no including any leading zeros)",
        ))),
    }
}

async fn autocomplete_equipment(
    State(state): State<WorkOrderRestState>,
    headers: HeaderMap,
    Query(query): Query<EquipmentAutocompleteQuery>,
) -> Result<Json<EquipmentAutocompletePage>, RestError> {
    let mut principal = principal_from_headers(&state, &headers).await?;
    principal.branch_scope =
        console_platform_authz::equipment_read_scope(&principal).map_err(RestError::from_kernel)?;
    let raw_query = normalize_management_no(&query.q)?;
    let limit = normalize_limit(query.limit, 10, 20)?;
    let org = current_org()
        .map_err(KernelError::from)
        .map_err(RestError::from_kernel)?;
    let prefix = format!("{raw_query}%");
    let mut builder = QueryBuilder::<Postgres>::new(
        r#"
        SELECT
            e.id, e.branch_id, e.equipment_no, e.management_no, e.model, e.status,
            e.specification, e.ton_text, e.maker, e.vin, e.vehicle_registration_no,
            c.id AS customer_id, c.name AS customer_name,
            s.id AS site_id, s.name AS site_name
        FROM registry_equipment e
        JOIN registry_customers c ON c.id = e.customer_id
        JOIN registry_sites s ON s.id = e.site_id
        WHERE
"#,
    );
    push_branch_scope_filter(
        &mut builder,
        &principal.branch_scope,
        BranchColumn::new("e.branch_id").map_err(RestError::from_kernel)?,
    );
    // management_no is leading-zero-insensitive (stored '010' matches typed
    // '10' / '10' + "hogi"); equipment_no/model keep the plain normalized prefix so
    // model / equipment-number search still works.
    builder.push(" AND (ltrim(e.management_no, '0') ILIKE ltrim(");
    builder.push_bind(raw_query.clone());
    builder.push(", '0') || '%'");
    builder.push(" OR e.equipment_no ILIKE ");
    builder.push_bind(prefix.clone());
    builder.push(" OR e.model ILIKE ");
    builder.push_bind(prefix);
    builder.push(") ORDER BY e.management_no ASC NULLS LAST, e.updated_at DESC LIMIT ");
    builder.push_bind(limit);
    let rows = with_org_conn::<_, _, RestError>(state.store.pool(), org, move |tx| {
        Box::pin(async move { Ok(builder.build().fetch_all(tx.as_mut()).await?) })
    })
    .await?;
    let items = rows
        .iter()
        .map(equipment_lookup_from_row)
        .collect::<Result<Vec<_>, _>>()?;

    Ok(Json(EquipmentAutocompletePage { items, limit }))
}
