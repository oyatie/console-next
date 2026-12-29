//! Thin HTTP handlers: extract, call the use case, map the refusal.

use axum::Json;
use axum::extract::{Extension, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use console_platform_access::{
    GrantOut, RoleOut, effective, employee_logins, former_job, grants, invites, log_review::record,
    notice, ops_holders, requests, roles,
};
use console_platform_authz::Principal;
use serde_json::Value;
use uuid::Uuid;

use crate::AccessRestState;
use crate::error::ApiResult;

type P = Extension<Principal>;
type S = State<AccessRestState>;

fn idempotency_key(headers: &HeaderMap) -> String {
    headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_owned()
}

pub(crate) async fn access_log(
    State(s): S,
    Extension(p): P,
    Query(q): Query<console_platform_access::log_review::feed::Query>,
) -> ApiResult<Json<Value>> {
    Ok(Json(
        console_platform_access::log_review::feed::get(&s.service, p, q).await?,
    ))
}

pub(crate) async fn get_access_log_review(
    State(s): S,
    Extension(p): P,
    Path(period): Path<String>,
) -> ApiResult<Json<Value>> {
    Ok(Json(record::get(&s.service, p, period).await?))
}

pub(crate) async fn start_access_log_review(
    State(s): S,
    Extension(p): P,
    Path(period): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    Ok(Json(
        record::start(&s.service, p, period, idempotency_key(&headers)).await?,
    ))
}

pub(crate) async fn record_access_log_finding(
    State(s): S,
    Extension(p): P,
    Path(period): Path<String>,
    headers: HeaderMap,
    Json(body): Json<record::FindingInput>,
) -> ApiResult<Json<Value>> {
    Ok(Json(
        record::finding(&s.service, p, period, idempotency_key(&headers), body).await?,
    ))
}

pub(crate) async fn complete_access_log_review(
    State(s): S,
    Extension(p): P,
    Path(period): Path<String>,
    headers: HeaderMap,
    body: Option<Json<record::CompleteInput>>,
) -> ApiResult<Json<Value>> {
    let step_up = body.and_then(|b| b.0.step_up);
    Ok(Json(
        record::complete(&s.service, p, period, idempotency_key(&headers), step_up).await?,
    ))
}

pub(crate) async fn list_roles(
    State(s): S,
    Extension(p): P,
    Query(q): Query<roles::StatusFilter>,
) -> ApiResult<Json<Vec<RoleOut>>> {
    Ok(Json(roles::list(&s.service, p, q).await?))
}

pub(crate) async fn get_role(
    State(s): S,
    Extension(p): P,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<RoleOut>> {
    Ok(Json(roles::get_one(&s.service, p, id).await?))
}

pub(crate) async fn role_versions(
    State(s): S,
    Extension(p): P,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<Value>>> {
    Ok(Json(roles::versions(&s.service, p, id).await?))
}

pub(crate) async fn create_role(
    State(s): S,
    Extension(p): P,
    Json(body): Json<roles::CreateRole>,
) -> ApiResult<(StatusCode, Json<RoleOut>)> {
    Ok((
        StatusCode::CREATED,
        Json(roles::create(&s.service, p, body).await?),
    ))
}

pub(crate) async fn update_role(
    State(s): S,
    Extension(p): P,
    Path(id): Path<Uuid>,
    Json(body): Json<roles::UpdateRole>,
) -> ApiResult<Json<RoleOut>> {
    Ok(Json(roles::update(&s.service, p, id, body).await?))
}

pub(crate) async fn set_role_status(
    State(s): S,
    Extension(p): P,
    Path(id): Path<Uuid>,
    Json(body): Json<roles::SetStatus>,
) -> ApiResult<Json<RoleOut>> {
    Ok(Json(roles::set_status(&s.service, p, id, body).await?))
}

pub(crate) async fn delete_role(
    State(s): S,
    Extension(p): P,
    Path(id): Path<Uuid>,
    Query(q): Query<roles::ExpectedVersion>,
) -> ApiResult<StatusCode> {
    roles::delete(&s.service, p, id, q).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn list_grants(
    State(s): S,
    Extension(p): P,
    Query(q): Query<grants::GrantQuery>,
) -> ApiResult<Json<Vec<GrantOut>>> {
    Ok(Json(grants::list(&s.service, p, q).await?))
}

pub(crate) async fn preview_grants(
    State(s): S,
    Extension(p): P,
    Json(body): Json<grants::Batch>,
) -> ApiResult<Json<Value>> {
    Ok(Json(grants::preview(&s.service, p, body).await?))
}

pub(crate) async fn apply_grants(
    State(s): S,
    Extension(p): P,
    Json(body): Json<grants::Apply>,
) -> ApiResult<Json<grants::ApplyOutcome>> {
    Ok(Json(grants::apply(&s.service, p, body).await?))
}

pub(crate) async fn account_effective(
    State(s): S,
    Extension(p): P,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    Ok(Json(effective::account(&s.service, p, id).await?))
}

pub(crate) async fn keep_roles(
    State(s): S,
    Extension(p): P,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    Ok(Json(former_job::keep(&s.service, p, id).await?))
}

pub(crate) async fn confirm_grant_notice(
    State(s): S,
    Extension(p): P,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    Ok(Json(notice::confirm(&s.service, p, id).await?))
}

pub(crate) async fn my_effective(State(s): S, Extension(p): P) -> ApiResult<Json<Value>> {
    Ok(Json(effective::me(&s.service, p).await?))
}

pub(crate) async fn ops_account(State(s): S, Extension(p): P) -> ApiResult<Json<Value>> {
    Ok(Json(effective::ops(&s.service, p).await?))
}

pub(crate) async fn designate_ops_holder(
    State(s): S,
    Extension(p): P,
    Json(body): Json<ops_holders::DesignateHolder>,
) -> ApiResult<Json<Value>> {
    Ok(Json(ops_holders::designate(&s.service, p, body).await?))
}

pub(crate) async fn release_ops_holder(
    State(s): S,
    Extension(p): P,
    Json(body): Json<ops_holders::ReleaseHolder>,
) -> ApiResult<Json<Value>> {
    Ok(Json(ops_holders::release(&s.service, p, body).await?))
}

pub(crate) async fn preview_invite(
    State(s): S,
    Extension(p): P,
    Json(body): Json<invites::PreviewInviteIn>,
) -> ApiResult<Json<Value>> {
    Ok(Json(invites::preview(&s.service, p, body).await?))
}

pub(crate) async fn create_invite(
    State(s): S,
    Extension(p): P,
    settled: Option<Extension<console_platform_request_context::ReadInviteReceipt>>,
    headers: HeaderMap,
    Json(body): Json<invites::CreateInviteIn>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let (created, out) = invites::create(
        &s.service,
        p,
        idempotency_key(&headers),
        body,
        settled.is_some(),
    )
    .await?;
    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(out)))
}

pub(crate) async fn create_employee_logins(
    State(s): S,
    Extension(p): P,
    Json(body): Json<employee_logins::EmployeeLoginsIn>,
) -> ApiResult<Json<Value>> {
    Ok(Json(employee_logins::create(&s.service, p, body).await?))
}

pub(crate) async fn ops_usage(
    State(s): S,
    Extension(p): P,
    Query(q): Query<effective::UsageQuery>,
) -> ApiResult<Json<Vec<Value>>> {
    Ok(Json(effective::ops_usage(&s.service, p, q).await?))
}

pub(crate) async fn create_request(
    State(s): S,
    Extension(p): P,
    Json(body): Json<requests::NewRequest>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let (created, request) = requests::create(&s.service, p, body).await?;
    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(request)))
}

pub(crate) async fn list_requests(State(s): S, Extension(p): P) -> ApiResult<Json<Vec<Value>>> {
    Ok(Json(requests::list(&s.service, p).await?))
}

pub(crate) async fn close_request(
    State(s): S,
    Extension(p): P,
    Path(id): Path<Uuid>,
    Json(body): Json<requests::Close>,
) -> ApiResult<Json<Value>> {
    Ok(Json(requests::close(&s.service, p, id, body).await?))
}

pub(crate) async fn granters(State(s): S, Extension(p): P) -> ApiResult<Json<Value>> {
    Ok(Json(requests::granters(&s.service, p).await?))
}
