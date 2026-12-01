// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_kernel_core::SupportTicketCommentId;
use console_support_application::{
    TicketDetail,
    revision::{CorrectComment, ReclassifyTicket, RevisionActor, RevisionPage},
};

pub const CLASSIFICATION: &str = "/api/v1/support/tickets/{id}/classification";
pub const CORRECTION: &str = "/api/v1/support/tickets/{id}/comments/{comment_id}/corrections";
pub const HISTORY: &str = "/api/v1/support/tickets/{id}/revision-history";

pub(super) fn routes() -> Router<SupportRestState> {
    Router::new()
        .route(CLASSIFICATION, post(classify))
        .route(CORRECTION, post(correct))
        .route(HISTORY, get(history))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TicketClassificationRequest {
    #[serde(with = "time::serde::rfc3339")]
    expected_updated_at: OffsetDateTime,
    category: TicketCategory,
    priority: TicketPriority,
    reason: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CommentCorrectionRequest {
    expected_revision: i64,
    body: String,
    reason: String,
}
#[derive(Deserialize)]
struct HistoryPage {
    offset: Option<i64>,
}

async fn classify(
    State(state): State<SupportRestState>,
    headers: HeaderMap,
    Path(id): Path<SupportTicketId>,
    Json(body): Json<TicketClassificationRequest>,
) -> Result<Json<TicketDetail>, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    authorize_on_ticket(&state, &principal, id, Feature::AssigneeManage).await?;
    state
        .store
        .reclassify_ticket(
            actor(&principal, id),
            ReclassifyTicket {
                expected_updated_at: body.expected_updated_at,
                category: body.category,
                priority: body.priority,
                reason: body.reason,
            },
        )
        .await
        .map_err(RestError::from_store)?;
    staff_detail(&state, &principal, id).await
}
async fn correct(
    State(state): State<SupportRestState>,
    headers: HeaderMap,
    Path((id, comment_id)): Path<(SupportTicketId, SupportTicketCommentId)>,
    Json(body): Json<CommentCorrectionRequest>,
) -> Result<Json<TicketDetail>, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    authorize_on_ticket(&state, &principal, id, Feature::AssigneeManage).await?;
    authorize_on_ticket(&state, &principal, id, Feature::WorkOrderStart).await?;
    state
        .store
        .correct_comment(
            actor(&principal, id),
            CorrectComment {
                comment_id,
                expected_revision: body.expected_revision,
                body: body.body,
                reason: body.reason,
            },
        )
        .await
        .map_err(RestError::from_store)?;
    staff_detail(&state, &principal, id).await
}
async fn history(
    State(state): State<SupportRestState>,
    headers: HeaderMap,
    Path(id): Path<SupportTicketId>,
    Query(page): Query<HistoryPage>,
) -> Result<Json<RevisionPage>, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    authorize_on_ticket(&state, &principal, id, Feature::AssigneeManage).await?;
    state
        .store
        .revision_history(id, page.offset.unwrap_or_default())
        .await
        .map(Json)
        .map_err(RestError::from_store)
}
fn actor(p: &Principal, id: SupportTicketId) -> RevisionActor {
    RevisionActor {
        ticket_id: id,
        actor: p.user_id,
        trace: TraceContext::generate(),
        now: OffsetDateTime::now_utc(),
    }
}
pub(super) async fn staff_detail(
    state: &SupportRestState,
    principal: &Principal,
    id: SupportTicketId,
) -> Result<Json<TicketDetail>, RestError> {
    let mut detail = state
        .store
        .get_ticket(
            id,
            principal.session_branches().as_scope(),
            CommentAudience::Internal,
        )
        .await
        .map_err(RestError::from_store)?;
    let can_write = match detail.ticket.branch_id {
        Some(branch) => {
            console_platform_authz::permit_branch(principal, Feature::WorkOrderStart, branch)
                .is_ok()
        }
        None => {
            console_platform_authz::permit_organization(principal, Feature::WorkOrderStart).is_ok()
        }
    };
    for comment in &mut detail.comments {
        comment.can_correct = can_write
            && comment.staff_authored
            && comment.author_user_id == Some(principal.user_id);
    }
    Ok(Json(detail))
}
