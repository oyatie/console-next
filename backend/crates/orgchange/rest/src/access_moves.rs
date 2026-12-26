// SPDX-License-Identifier: LicenseRef-Proprietary
//! What becomes of the access given on the departments a change closes.
use crate::*;
use console_orgchange_adapter_postgres::AccessStepUp;
use console_orgchange_domain::{AccessMoveChoice, AccessMoves};
use console_platform_request_context::audit_context::access_log::AccessRecord;

const MAX_MOVES: usize = 200;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ChooseAccessMovesRequest {
    moves: Vec<AccessMoveChoice>,
    #[serde(default, rename = "step_up")]
    step_up: Option<AccessStepUp>,
}

/// Whether `p` may read the change. Somebody who only manages access may not, and still meets
/// what they may decide.
async fn reads(s: &OrgChangeRestState, p: &Principal, id: Uuid) -> Result<bool, RestError> {
    if allow_read(p).is_err() {
        return Ok(false);
    }
    match reveal(s, p, id).await {
        Ok(()) => Ok(true),
        Err(refusal) if refusal.is_missing() => Ok(false),
        Err(refusal) => Err(refusal),
    }
}

async fn recorded(
    s: &OrgChangeRestState,
    p: &Principal,
    id: Uuid,
    found: &AccessMoves,
) -> Result<Json<serde_json::Value>, RestError> {
    let named = found.moves.iter().map(|m| m.account_id);
    let users: Vec<Uuid> = named.filter(|account| !account.is_nil()).collect();
    let read = AccessRecord {
        action: "org_change.access_moves.read",
        target_type: "org_change",
        target_id: id.to_string(),
        subject_ids: &[],
        reader_subject: None,
        details: json!({}),
    };
    access_log::record(s, p, read, &users).await?;
    respond(found)
}

pub(crate) async fn access_moves(
    State(s): State<OrgChangeRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, RestError> {
    let p = principal(&s, &h).await?;
    let reads = reads(&s, &p, id).await?;
    let found = s.store.access_moves(p.user_id, id, reads).await;
    recorded(&s, &p, id, &found.map_err(RestError::store)?).await
}

pub(crate) async fn choose_access_moves(
    State(s): State<OrgChangeRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<ChooseAccessMovesRequest>,
) -> Result<Json<serde_json::Value>, RestError> {
    let p = principal(&s, &h).await?;
    if b.moves.is_empty() || b.moves.len() > MAX_MOVES {
        return Err(RestError::kernel(KernelError::validation(
            "send 1 to 200 choices",
        )));
    }
    let reads = reads(&s, &p, id).await?;
    let store = &s.store;
    let found = store.choose_access_moves(&p, id, reads, b.moves, b.step_up);
    recorded(&s, &p, id, &found.await.map_err(RestError::store)?).await
}
