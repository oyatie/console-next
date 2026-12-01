// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

pub const EQUIPMENT_CONSOLE_PATHS: &[&str] = &[
    EQUIPMENT_SUBSTITUTES_PATH_TEMPLATE,
    EQUIPMENT_SUBSTITUTIONS_PATH,
    EQUIPMENT_SUBSTITUTION_RETURN_PATH_TEMPLATE,
    EQUIPMENT_OWNERSHIP_TRANSFERS_PATH_TEMPLATE,
    EQUIPMENT_OWNERSHIP_TRANSFER_DECISION_PATH_TEMPLATE,
    EQUIPMENT_LIST_PATH,
    EQUIPMENT_PATH,
    EQUIPMENT_TIMELINE_GRAPH_PATH_TEMPLATE,
    OBJECT_ACTION_CATALOG_PATH,
    OBJECT_ACTION_EXECUTE_PATH,
    EQUIPMENT_ID_PATH_TEMPLATE,
    EQUIPMENT_VERSIONS_PATH_TEMPLATE,
    EQUIPMENT_VERSION_ROLLBACK_PATH_TEMPLATE,
    EQUIPMENT_IMPORT_PATH,
];

pub fn router(state: RegistryRestState) -> Router {
    let extra = Router::new()
        .route(
            EQUIPMENT_BY_LOCATION_PATH,
            get(super::equipment_by_location),
        )
        .route(CUSTOMERS_PATH, post(super::create_customer))
        .route(SITES_PATH, post(super::create_site))
        .route(
            SITE_ID_PATH_TEMPLATE,
            axum::routing::patch(super::update_site),
        )
        .with_state(state.clone());
    let extra = console_platform_request_context::with_request_context(
        extra,
        state.jwt_verifier.clone(),
        state.store.pool().clone(),
    );
    equipment_router(state).merge(extra)
}
pub fn equipment_router(state: RegistryRestState) -> Router {
    let router = Router::new()
        .route(
            EQUIPMENT_SUBSTITUTES_PATH_TEMPLATE,
            get(super::list_equipment_substitutes),
        )
        .route(
            EQUIPMENT_SUBSTITUTIONS_PATH,
            post(super::assign_equipment_substitute),
        )
        .route(
            EQUIPMENT_SUBSTITUTION_RETURN_PATH_TEMPLATE,
            post(super::return_equipment_substitute),
        )
        .route(
            EQUIPMENT_OWNERSHIP_TRANSFERS_PATH_TEMPLATE,
            get(super::list_equipment_ownership_transfers)
                .post(super::create_equipment_ownership_transfer),
        )
        .route(
            EQUIPMENT_OWNERSHIP_TRANSFER_DECISION_PATH_TEMPLATE,
            post(super::decide_equipment_ownership_transfer),
        )
        .route(EQUIPMENT_LIST_PATH, get(super::list_equipment))
        .route(EQUIPMENT_PATH, post(super::create_equipment))
        .route(
            EQUIPMENT_TIMELINE_GRAPH_PATH_TEMPLATE,
            get(super::get_equipment_timeline_graph),
        )
        .route(
            OBJECT_ACTION_CATALOG_PATH,
            get(super::get_object_action_catalog),
        )
        .route(
            OBJECT_ACTION_EXECUTE_PATH,
            post(super::execute_object_action),
        )
        .route(
            EQUIPMENT_ID_PATH_TEMPLATE,
            get(super::get_equipment)
                .patch(super::update_equipment)
                .delete(super::delete_equipment),
        )
        .route(
            EQUIPMENT_VERSIONS_PATH_TEMPLATE,
            get(super::list_equipment_versions),
        )
        .route(
            EQUIPMENT_VERSION_ROLLBACK_PATH_TEMPLATE,
            post(super::rollback_equipment),
        )
        .with_state(state.clone());
    routes::with_import_limit(router, state).layer(axum::Extension(
        console_platform_request_context::tenant_module::TenantModule::Equipment,
    ))
}

/// A quoted last-modified timestamp from the equipment detail. Omission preserves the legacy wire contract.
pub(super) fn expected_revision(headers: &HeaderMap) -> Result<Option<OffsetDateTime>, RestError> {
    headers
        .get(axum::http::header::IF_MATCH)
        .map(|header| {
            let quoted = header
                .to_str()
                .ok()
                .and_then(|s| s.strip_prefix('"'))
                .and_then(|s| s.strip_suffix('"'))
                .ok_or_else(|| {
                    RestError::validation("If-Match must contain a quoted equipment timestamp")
                })?;
            OffsetDateTime::parse(quoted, &time::format_description::well_known::Rfc3339)
                .map_err(|_| RestError::validation("invalid equipment revision"))
        })
        .transpose()
}
