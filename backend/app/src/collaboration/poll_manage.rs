// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_kernel_core::OrgId;
use console_platform_db::with_audits;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DraftEdit {
    #[serde(with = "time::serde::rfc3339")]
    expected_updated_at: OffsetDateTime,
    title: String,
    question: String,
    options: Vec<String>,
    allow_multiple: bool,
    anonymity: PollAnonymity,
    #[serde(default, with = "time::serde::rfc3339::option")]
    closes_at: Option<OffsetDateTime>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Transition {
    #[serde(with = "time::serde::rfc3339")]
    expected_updated_at: OffsetDateTime,
    status: PollStatus,
}

enum Change {
    Edit(DraftEdit),
    Transition(Transition),
}

pub(super) async fn edit(
    State(state): State<CollaborationState>,
    Extension(principal): Extension<Principal>,
    Path(id): Path<Uuid>,
    Json(body): Json<DraftEdit>,
) -> Result<Json<PollResponse>, CollaborationError> {
    apply(&state, principal, id, Change::Edit(body))
        .await
        .map(Json)
}

pub(super) async fn transition(
    State(state): State<CollaborationState>,
    Extension(principal): Extension<Principal>,
    Path(id): Path<Uuid>,
    Json(body): Json<Transition>,
) -> Result<Json<PollResponse>, CollaborationError> {
    apply(&state, principal, id, Change::Transition(body))
        .await
        .map(Json)
}

async fn apply(
    state: &CollaborationState,
    principal: Principal,
    id: Uuid,
    change: Change,
) -> Result<PollResponse, CollaborationError> {
    authorize_collaboration_member(&principal)?;
    let org = principal.org_id;
    with_audits::<_, _, CollaborationError>(&state.pool, org, |tx| {
        Box::pin(change_tx(tx, principal, id, change))
    })
    .await
}

async fn change_tx(
    tx: &mut Transaction<'_, Postgres>,
    principal: Principal,
    id: Uuid,
    change: Change,
) -> Result<(PollResponse, Vec<AuditEvent>), CollaborationError> {
    let org = principal.org_id;
    let actor = principal.user_id;
    let user = *actor.as_uuid();
    let exists: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM collaboration_polls WHERE id=$1 FOR UPDATE")
            .bind(id)
            .fetch_optional(tx.as_mut())
            .await?;
    if exists.is_none() {
        return Err(CollaborationError::not_found("poll not found"));
    }
    let before = visible_poll(tx, &principal, id).await?;
    if before.target_scope_type == ScopeType::Personal && before.created_by != Some(user) {
        return Err(CollaborationError::not_found("poll not found"));
    }
    let branch = calendar_access::authorize_audience(
        &principal,
        before.target_scope_type,
        before.target_scope_ref.as_deref(),
    )?;
    if let Some(branch) = branch {
        calendar_access::require_active_branch(tx, org, branch).await?;
    }
    let expected = match &change {
        Change::Edit(edit) => edit.expected_updated_at,
        Change::Transition(action) => action.expected_updated_at,
    };
    if before.updated_at != expected {
        return Err(KernelError::conflict("poll changed; refresh before submitting").into());
    }
    let action = match change {
        Change::Edit(edit) => {
            if before.status != PollStatus::Draft {
                return Err(KernelError::conflict("only draft ballots can be revised").into());
            }
            let normalized = normalize_poll(
                CreatePollRequest {
                    target_scope_type: before.target_scope_type,
                    target_scope_ref: before.target_scope_ref.clone(),
                    title: edit.title,
                    question: edit.question,
                    options: edit.options,
                    allow_multiple: edit.allow_multiple,
                    anonymity: edit.anonymity,
                    closes_at: edit.closes_at,
                    status: PollStatus::Draft,
                    object_type: before.object_type.clone(),
                    object_id: before.object_id,
                },
                &user,
            )?;
            let revision = sqlx::query_scalar("UPDATE collaboration_polls SET title=$2,question=$3,anonymity=$4,allow_multiple=$5,
                    closes_at=$6,updated_by=$7,updated_at=GREATEST(clock_timestamp(),updated_at+interval '1 microsecond'),
                    option_revision=option_revision+1 WHERE id=$1 RETURNING option_revision")
                    .bind(id).bind(&normalized.title).bind(&normalized.question).bind(normalized.anonymity.as_db())
                    .bind(normalized.allow_multiple).bind(normalized.closes_at).bind(user).fetch_one(tx.as_mut()).await?;
            append_options(tx, org, id, revision, &normalized.options).await?;
            "collaboration.poll.revise"
        }
        Change::Transition(next) => {
            use PollStatus::{Archived, Closed, Draft, Open};
            if !matches!(
                (before.status, next.status),
                (Draft, Open | Archived) | (Open, Closed) | (Closed, Archived)
            ) {
                return Err(KernelError::conflict("invalid poll status transition").into());
            }
            if next.status == Open
                && before
                    .closes_at
                    .is_some_and(|end| end <= OffsetDateTime::now_utc())
            {
                return Err(CollaborationError::validation(
                    "opening a poll requires a future closing time",
                ));
            }
            sqlx::query("UPDATE collaboration_polls SET status=$2, updated_by=$3,
                    updated_at=GREATEST(clock_timestamp(),updated_at+interval '1 microsecond') WHERE id=$1")
                    .bind(id).bind(next.status.as_db()).bind(user).execute(tx.as_mut()).await?;
            "collaboration.poll.transition"
        }
    };
    let after = load_poll_response(tx, id, user).await?;
    let previous = snapshot(&before);
    let current = snapshot(&after);
    insert_poll_lifecycle_event(
        tx,
        PollLifecycleEvent {
            org,
            poll_id: id,
            action,
            actor: Some(actor),
            summary: action,
            before_snap: Some(previous.clone()),
            after_snap: Some(current.clone()),
        },
    )
    .await?;
    let audit = AuditEvent::new(
        Some(actor),
        AuditAction::new(action)?,
        "collaboration_poll",
        id.to_string(),
        TraceContext::generate(),
        after.updated_at,
    )
    .with_org(org)
    .with_snapshots(Some(previous), Some(current));
    Ok((after, vec![audit]))
}

fn snapshot(poll: &PollResponse) -> Value {
    json!({"status":poll.status, "title":poll.title, "question":poll.question,
        "options":poll.options.iter().map(|o| &o.label).collect::<Vec<_>>(),
        "anonymity":poll.anonymity, "allow_multiple":poll.allow_multiple,
        "closes_at":poll.closes_at.map(|t| t.to_string())})
}

pub(super) async fn append_options(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    id: Uuid,
    revision: i32,
    options: &[String],
) -> Result<(), CollaborationError> {
    sqlx::query("INSERT INTO collaboration_poll_options(org_id,poll_id,revision,label,position)
        SELECT $1,$2,$3,item.label,(item.ord-1)::int FROM unnest($4::text[]) WITH ORDINALITY AS item(label,ord)")
        .bind(*org.as_uuid()).bind(id).bind(revision).bind(options).execute(tx.as_mut()).await?;
    Ok(())
}

async fn visible_poll(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    id: Uuid,
) -> Result<PollResponse, CollaborationError> {
    let audience = scope_visibility_sql(
        "target_scope_type",
        "target_scope_ref",
        "created_by",
        "$2",
        "$3",
        "$4",
        "$5",
    );
    let sql = format!(
        "SELECT id FROM collaboration_polls WHERE id=$1 AND (status <> 'DRAFT' OR created_by=$3) AND {audience}"
    );
    let (all, branches) = audience_branch_binds(principal);
    let user = *principal.user_id.as_uuid();
    let found = sqlx::query_scalar::<_, Uuid>(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(user.to_string())
        .bind(user)
        .bind(all)
        .bind(branches)
        .fetch_optional(tx.as_mut())
        .await?;
    if found.is_none() {
        return Err(CollaborationError::not_found("poll not found"));
    }
    load_poll_response(tx, id, user).await
}

#[derive(Deserialize)]
pub(super) struct HistoryQuery {
    #[serde(default)]
    offset: i64,
}

#[derive(Serialize)]
pub(super) struct HistoryPage {
    items: Vec<HistoryEntry>,
    next_offset: Option<i64>,
}
#[derive(Serialize, sqlx::FromRow)]
struct HistoryEntry {
    action: String,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    status: Option<String>,
    title: Option<String>,
}

pub(super) async fn history(
    State(state): State<CollaborationState>,
    Extension(principal): Extension<Principal>,
    Path(id): Path<Uuid>,
    Query(query): Query<HistoryQuery>,
) -> Result<Json<HistoryPage>, CollaborationError> {
    authorize_collaboration_member(&principal)?;
    if query.offset < 0 {
        return Err(CollaborationError::validation("offset must be nonnegative"));
    }
    with_org_conn::<_,_,CollaborationError>(&state.pool,principal.org_id,|tx| { Box::pin(async move {
        let poll = visible_poll(tx,&principal,id).await?;
        // Voter activity is excluded even from named-ballot lifecycle history.
        let mut items=sqlx::query_as::<_,HistoryEntry>("SELECT action,created_at,after_snap->>'status' AS status,
            after_snap->>'title' AS title FROM collaboration_poll_events
            WHERE poll_id=$1 AND (action <> 'collaboration.poll.revise' OR $3) AND action IN ('collaboration.poll.create','collaboration.poll.revise','collaboration.poll.transition')
            ORDER BY created_at DESC,id DESC LIMIT 26 OFFSET $2")
            .bind(id).bind(query.offset).bind(poll.created_by == Some(*principal.user_id.as_uuid())).fetch_all(tx.as_mut()).await?;
        let next_offset=if items.len()>25 {items.pop();Some(query.offset.saturating_add(25))}else{None};
        Ok(Json(HistoryPage{items,next_offset}))
    })}).await
}
