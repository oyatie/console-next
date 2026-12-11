// SPDX-License-Identifier: LicenseRef-Proprietary
//! The Done and Reference tabs beside the open list, one item's activity, and its snooze.
use axum::Router;
use axum::routing::{delete, get, post};

use super::{ActionInboxState, activity, done, reference, snooze};

#[path = "comments.rs"]
mod comments;

pub const ME_ACTION_INBOX_DONE_PATH: &str = "/api/v1/me/action-inbox/done";
pub const ME_ACTION_INBOX_REFERENCE_PATH: &str = "/api/v1/me/action-inbox/reference";
pub const ME_ACTION_INBOX_REFERENCE_READ_PATH: &str = "/api/v1/me/action-inbox/reference/{id}/read";
pub const ME_ACTION_INBOX_ITEM_ACTIVITY_PATH: &str = "/api/v1/me/action-inbox/items/{id}/activity";
pub const ME_ACTION_INBOX_ITEM_SNOOZE_PATH: &str = "/api/v1/me/action-inbox/items/{id}/snooze";
pub const ME_ACTION_INBOX_ITEM_COMMENTS_PATH: &str = "/api/v1/me/action-inbox/items/{id}/comments";
pub const ME_ACTION_INBOX_ITEM_COMMENT_PATH: &str =
    "/api/v1/me/action-inbox/items/{id}/comments/{comment_id}";

pub(super) fn routes(router: Router<ActionInboxState>) -> Router<ActionInboxState> {
    router
        .route(ME_ACTION_INBOX_DONE_PATH, get(done::list))
        .route(ME_ACTION_INBOX_REFERENCE_PATH, get(reference::list))
        .route(ME_ACTION_INBOX_REFERENCE_READ_PATH, post(reference::read))
        .route(ME_ACTION_INBOX_ITEM_ACTIVITY_PATH, get(activity::list))
        .route(
            ME_ACTION_INBOX_ITEM_SNOOZE_PATH,
            post(snooze::put).delete(snooze::remove),
        )
        .route(
            ME_ACTION_INBOX_ITEM_COMMENTS_PATH,
            get(comments::list).post(comments::create),
        )
        .route(
            ME_ACTION_INBOX_ITEM_COMMENT_PATH,
            delete(comments::redact::remove),
        )
}
