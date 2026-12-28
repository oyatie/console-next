use crate::access_log;
use crate::authz::directory_read_scope;
use crate::context::{principal_from_headers, resolve_request_principal};
use crate::directory::dto::DirectoryListRequest;
use crate::directory::dto::VisibleDirectoryPerson;
use crate::directory::page::DirectoryPage;
use crate::error::RestError;
use crate::state::IdentityRestState;
use axum::Json;
use axum::extract::Extension;
use axum::extract::Query;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use console_identity_application::DirectoryListQuery;
use console_platform_authz::{
    AccountReach, Action, Feature, Principal, account_scope, authorize_org_wide,
};

pub(crate) async fn list_directory_people(
    State(state): State<IdentityRestState>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Query(request): Query<DirectoryListRequest>,
) -> Result<impl IntoResponse, RestError> {
    let principal = resolve_request_principal(&state, principal, &headers).await?;
    let scope = directory_read_scope(&principal)?;
    // Who holds a role is not for every reader of the employee list.
    if request.without_role {
        authorize_org_wide(&principal, Action::new(Feature::UserManage))
            .map_err(RestError::from_kernel)?;
    }
    let query = request.into_query()?;
    let works_elsewhere = match query.employee_id {
        Some(employee) => Some(
            state
                .store
                .employee_reach(account_scope(&principal), employee)
                .await
                .map_err(RestError::from_store)?
                == AccountReach::Shared,
        ),
        None => None,
    };
    let page = state
        .store
        .list_directory_for_reader(&principal, &scope, query)
        .await
        .map_err(RestError::from_store)?;
    access_log::record_account_page_read(state.pool(), &principal, "directory.list_read", &page)
        .await?;
    Ok(Json(DirectoryPage {
        works_elsewhere,
        ..DirectoryPage::from(page)
    }))
}

pub(crate) async fn list_visible_directory_people(
    state: &IdentityRestState,
    headers: &HeaderMap,
) -> Result<Vec<VisibleDirectoryPerson>, RestError> {
    let principal = principal_from_headers(state, headers).await?;
    let scope = directory_read_scope(&principal)?;
    let org = principal.org_id;
    let page = console_platform_request_context::scope_org(org, async {
        state
            .store
            .list_directory_for_reader(
                &principal,
                &scope,
                DirectoryListQuery {
                    search: None,
                    employee_id: None,
                    without_role: false,
                    team: None,
                    branch_id: None,
                    roles: Vec::new(),
                    include_inactive: false,
                    limit: Some(100),
                    offset: Some(0),
                },
            )
            .await
    })
    .await
    .map_err(RestError::from_store)?;
    access_log::record_account_page_read(state.pool(), &principal, "directory.list_read", &page)
        .await?;
    page.items
        .into_iter()
        .map(VisibleDirectoryPerson::try_from)
        .collect()
}
