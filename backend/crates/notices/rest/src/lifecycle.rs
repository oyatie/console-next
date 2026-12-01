// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_notices_application::{ChangeNotice, NoticeChange, NoticeSummary};

pub const CORRECT: &str = "/api/v1/notices/{id}/correct";
pub const WITHDRAW: &str = "/api/v1/notices/{id}/withdraw";
pub const DISCARD: &str = "/api/v1/notices/{id}/discard";

pub(super) fn router() -> Router<NoticeRestState> {
    Router::new()
        .route(CORRECT, post(correct))
        .route(WITHDRAW, post(withdraw))
        .route(DISCARD, post(discard))
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CorrectNoticeRequest {
    #[serde(with = "time::serde::rfc3339")]
    expected_updated_at: time::OffsetDateTime,
    reason: String,
    title: String,
    body: String,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ChangeNoticeRequest {
    #[serde(with = "time::serde::rfc3339")]
    expected_updated_at: time::OffsetDateTime,
    reason: String,
}
async fn correct(
    State(state): State<NoticeRestState>,
    headers: HeaderMap,
    Path(id): Path<NoticeId>,
    Json(body): Json<CorrectNoticeRequest>,
) -> Result<Json<NoticeSummary>, RestError> {
    let change = NoticeChange::Correct {
        title: body.title,
        body: body.body,
    };
    apply(
        state,
        headers,
        id,
        ChangeNoticeRequest {
            expected_updated_at: body.expected_updated_at,
            reason: body.reason,
        },
        change,
    )
    .await
}
async fn withdraw(
    State(state): State<NoticeRestState>,
    headers: HeaderMap,
    Path(id): Path<NoticeId>,
    Json(body): Json<ChangeNoticeRequest>,
) -> Result<Json<NoticeSummary>, RestError> {
    apply(state, headers, id, body, NoticeChange::Withdraw).await
}
async fn discard(
    State(state): State<NoticeRestState>,
    headers: HeaderMap,
    Path(id): Path<NoticeId>,
    Json(body): Json<ChangeNoticeRequest>,
) -> Result<Json<NoticeSummary>, RestError> {
    apply(state, headers, id, body, NoticeChange::Discard).await
}
async fn apply(
    state: NoticeRestState,
    headers: HeaderMap,
    id: NoticeId,
    body: ChangeNoticeRequest,
    action: NoticeChange,
) -> Result<Json<NoticeSummary>, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    require_notice_manager(&principal)?;
    state
        .store
        .change(ChangeNotice {
            id,
            actor: principal.user_id,
            expected_updated_at: body.expected_updated_at,
            reason: body.reason,
            action,
            trace: TraceContext::generate(),
            occurred_at: time::OffsetDateTime::now_utc(),
        })
        .await
        .map(Json)
        .map_err(RestError::from_store)
}
