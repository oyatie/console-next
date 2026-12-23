// SPDX-License-Identifier: LicenseRef-Proprietary
//! Messages voluntarily shared with the vendor. This grants no tenant access.
mod ledger;
mod redact;
mod waiting;

use crate::{PlatformError, PlatformRestState, support_store};
use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    routing::get,
};
use console_kernel_core::{OrgId, UserId};
use console_platform_authz::{
    PlatformPrincipal, Principal,
    cedar_pbac::{
        actions::support_session::Action,
        visible::{load_facts, load_operator_facts},
    },
};
use console_platform_db::support::{self, SupportError};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

pub(super) const TENANT: &str = "/api/v1/tenant/platform-requests";
pub(super) const WAITING: &str = "/api/platform/requests/waiting";
pub(super) const PLATFORM: &str = "/api/platform/requests";

pub(super) fn tenant_routes(router: Router<PlatformRestState>) -> Router<PlatformRestState> {
    router.route(TENANT, get(mine).post(submit).delete(redact_mine))
}
pub(super) fn operator_routes(router: Router<PlatformRestState>) -> Router<PlatformRestState> {
    router
        .route(PLATFORM, get(queue).post(respond).delete(redact_queued))
        .route(WAITING, get(waiting::list).put(waiting::assign))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    request_id: Option<Uuid>,
    before: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Queue {
    org_id: Uuid,
    request_id: Option<Uuid>,
    before: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Conversation {
    request_id: Uuid,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct QueuedConversation {
    org_id: Uuid,
    request_id: Uuid,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum PlatformRequestCategory {
    Support,
    Feature,
}
impl PlatformRequestCategory {
    fn as_str(self) -> &'static str {
        match self {
            Self::Support => "SUPPORT",
            Self::Feature => "FEATURE",
        }
    }
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum PlatformRequestAction {
    Open,
    Reply,
    Resolve,
    Reopen,
}
impl PlatformRequestAction {
    fn as_str(self) -> &'static str {
        match self {
            Self::Open => "OPEN",
            Self::Reply => "REPLY",
            Self::Resolve => "RESOLVE",
            Self::Reopen => "REOPEN",
        }
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum FeatureDisposition {
    InReview,
    Planned,
    Delivered,
    NotPlanned,
}

impl FeatureDisposition {
    fn as_str(self) -> &'static str {
        match self {
            Self::InReview => "IN_REVIEW",
            Self::Planned => "PLANNED",
            Self::Delivered => "DELIVERED",
            Self::NotPlanned => "NOT_PLANNED",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Message {
    id: Uuid,
    request_id: Uuid,
    expected_revision: i32,
    category: PlatformRequestCategory,
    action: PlatformRequestAction,
    message: String,
    disposition: Option<FeatureDisposition>,
}

struct Viewer {
    org: OrgId,
    actor: UserId,
    vendor: bool,
}
impl Viewer {
    fn account(p: &Principal) -> Result<Self, PlatformError> {
        if p.support.is_some() || p.org_id == OrgId::platform() {
            return Err(PlatformError::forbidden("tenant account required"));
        }
        Ok(Self {
            org: p.org_id,
            actor: p.user_id,
            vendor: false,
        })
    }
    fn operator(p: &PlatformPrincipal, id: Uuid) -> Result<Self, PlatformError> {
        let org = OrgId::from_uuid(id);
        if org == OrgId::platform() {
            return Err(PlatformError::forbidden("select a tenant"));
        }
        Ok(Self {
            org,
            actor: p.user_id,
            vendor: true,
        })
    }

    async fn begin(
        &self,
        state: &PlatformRestState,
    ) -> Result<Transaction<'static, Postgres>, PlatformError> {
        let mut tx = state.pool.begin().await.map_err(SupportError::from)?;
        let actor_org = if self.vendor {
            OrgId::platform()
        } else {
            self.org
        };
        let facts = if self.vendor {
            load_operator_facts(&mut tx, self.actor, None, None).await
        } else {
            support::arm(&mut tx, self.org).await?;
            let account = load_facts(&mut tx, self.org, *self.actor.as_uuid())
                .await
                .map_err(|_| PlatformError::forbidden("active account required"))?;
            account.support_session(&mut tx, None).await
        }
        .map_err(|_| PlatformError::forbidden("active account required"))?;
        support_store::require_support(Action::Cases, self.actor, actor_org, self.org, facts)?;
        // Staff keep answering a suspended customer; its own accounts need an active one.
        support_store::arm_customer(&mut tx, self.org, self.vendor).await?;
        Ok(tx)
    }

    fn requester(&self) -> Option<Uuid> {
        (!self.vendor).then_some(*self.actor.as_uuid())
    }
}

async fn mine(
    State(state): State<PlatformRestState>,
    Extension(p): Extension<Principal>,
    Query(page): Query<Page>,
) -> Result<Json<Value>, PlatformError> {
    ledger::list(&state, Viewer::account(&p)?, page).await
}
async fn submit(
    State(state): State<PlatformRestState>,
    Extension(p): Extension<Principal>,
    Json(body): Json<Message>,
) -> Result<Json<Value>, PlatformError> {
    ledger::write(&state, Viewer::account(&p)?, body).await
}
async fn queue(
    State(state): State<PlatformRestState>,
    Extension(p): Extension<PlatformPrincipal>,
    Query(q): Query<Queue>,
) -> Result<Json<Value>, PlatformError> {
    ledger::list(
        &state,
        Viewer::operator(&p, q.org_id)?,
        Page {
            request_id: q.request_id,
            before: q.before,
        },
    )
    .await
}
async fn respond(
    State(state): State<PlatformRestState>,
    Extension(p): Extension<PlatformPrincipal>,
    Query(target): Query<super::support::Target>,
    Json(body): Json<Message>,
) -> Result<Json<Value>, PlatformError> {
    ledger::write(&state, Viewer::operator(&p, target.org_id)?, body).await
}
async fn redact_mine(
    State(state): State<PlatformRestState>,
    Extension(p): Extension<Principal>,
    Query(c): Query<Conversation>,
) -> Result<Json<Value>, PlatformError> {
    redact::conversation(&state, Viewer::account(&p)?, c.request_id, None).await
}
/// Staff erase a customer's words for good: a fresh passkey assertion and a stated reason.
async fn redact_queued(
    State(state): State<PlatformRestState>,
    Extension(p): Extension<PlatformPrincipal>,
    Query(c): Query<QueuedConversation>,
    Json(body): Json<redact::StaffRedaction>,
) -> Result<Json<Value>, PlatformError> {
    let viewer = Viewer::operator(&p, c.org_id)?;
    crate::step_up::require_platform_step_up(
        &state,
        &p,
        body.step_up,
        "enroll a passkey before removing a customer's text",
        "removing a customer's text requires a step-up assertion of your passkey",
    )
    .await?;
    redact::conversation(&state, viewer, c.request_id, Some(body.reason_code)).await
}
