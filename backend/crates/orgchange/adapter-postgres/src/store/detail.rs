use crate::*;

pub(crate) async fn load_detail(
    tx: Tx<'_, '_>,
    id: Uuid,
) -> Result<Option<OrgChangeDetail>, PgOrgChangeError> {
    let Some(row) = sqlx::query(SELECT_REQUEST)
        .bind(id)
        .fetch_optional(tx.as_mut())
        .await?
    else {
        return Ok(None);
    };
    let now = OffsetDateTime::now_utc();
    let org = current_org().map_err(KernelError::from)?;
    let at = apply_time_in_tx(tx, org, now).await?;
    let summary = summary_from_row(tx, &row, at, now).await?;
    let proposal_json: Value = row.try_get("proposal")?;
    let proposal = parse_proposal(&proposal_json)?;
    let preflight = preflight_from_row(&row, summary.status)?;

    let step_rows = sqlx::query(concat!(
        "SELECT s.id, s.step_order, s.role_key, s.decision, s.decided_by, \
         u.display_name AS decided_by_name, s.decided_at, s.due_at, \
         s.assigned_user_id, au.display_name AS assigned_user_name, \
         s.acted_as_delegate_for, du.display_name AS acted_as_delegate_for_name, s.memo, ",
        delegate_name!(),
        " FROM org_change_approval_steps s \
         LEFT JOIN person_accounts_current u ON u.id = s.decided_by \
         LEFT JOIN person_accounts_current au ON au.id = s.assigned_user_id \
         LEFT JOIN person_accounts_current du ON du.id = s.acted_as_delegate_for \
         WHERE s.request_id = $1 \
           AND s.round = (SELECT COALESCE(MAX(m.round), 1) FROM org_change_approval_steps m WHERE m.request_id = $1) \
         ORDER BY s.step_order",
    ))
    .bind(id)
    .fetch_all(tx.as_mut())
    .await?;
    let mut approval_steps = Vec::with_capacity(step_rows.len());
    for step in &step_rows {
        approval_steps.push(ApprovalStepView {
            id: step.try_get("id")?,
            step_order: step.try_get("step_order")?,
            role_key: console_orgchange_domain::validate_approval_role_key(
                step.try_get::<String, _>("role_key")?.as_str(),
            )?,
            decision: StepDecision::from_db(step.try_get::<String, _>("decision")?.as_str())?,
            decided_by: step.try_get("decided_by")?,
            decided_by_name: step.try_get("decided_by_name")?,
            decided_at: step.try_get("decided_at")?,
            due_at: step.try_get("due_at")?,
            assigned_user_id: step.try_get("assigned_user_id")?,
            assigned_user_name: step.try_get("assigned_user_name")?,
            assigned_delegate_name: step.try_get("assigned_delegate_name")?,
            acted_as_delegate_for: step.try_get("acted_as_delegate_for")?,
            acted_as_delegate_for_name: step.try_get("acted_as_delegate_for_name")?,
            memo: step.try_get("memo")?,
        });
    }

    let item_rows = sqlx::query(
        "SELECT i.id, i.item_key, i.done, i.done_by, u.display_name AS done_by_name, \
         i.done_at, i.memo \
         FROM org_change_settlement_items i LEFT JOIN person_accounts_current u ON u.id = i.done_by \
         WHERE i.request_id = $1",
    )
    .bind(id)
    .fetch_all(tx.as_mut())
    .await?;
    let mut settlement_items = Vec::with_capacity(item_rows.len());
    for item in &item_rows {
        let key = item.try_get::<String, _>("item_key")?;
        let key = SettlementKey::ALL
            .into_iter()
            .find(|k| k.as_db() == key)
            .ok_or_else(|| KernelError::internal("unknown settlement item key"))?;
        settlement_items.push(SettlementItemView {
            id: item.try_get("id")?,
            item_key: key,
            label: key.label().to_owned(),
            done: item.try_get("done")?,
            done_by: item.try_get("done_by")?,
            done_by_name: item.try_get("done_by_name")?,
            done_at: item.try_get("done_at")?,
            memo: item.try_get("memo")?,
        });
    }
    // Design order (§3.9.3), not key order.
    settlement_items.sort_by_key(|item| {
        SettlementKey::ALL
            .iter()
            .position(|k| *k == item.item_key)
            .unwrap_or(usize::MAX)
    });

    let event_rows = sqlx::query(
        "SELECT e.actor, u.display_name AS actor_name, e.action, e.from_status, \
         e.to_status, e.reason, e.reason_code, e.created_at \
         FROM org_change_events e LEFT JOIN person_accounts_current u ON u.id = e.actor \
         WHERE e.request_id = $1 \
         ORDER BY e.created_at, \
           array_position(ARRAY['date.passed', 'effectuate'], e.action) NULLS FIRST, e.id",
    )
    .bind(id)
    .fetch_all(tx.as_mut())
    .await?;
    let mut events = Vec::with_capacity(event_rows.len());
    for event in &event_rows {
        events.push(OrgChangeEventView {
            at: event.try_get("created_at")?,
            actor: event.try_get("actor")?,
            actor_name: event.try_get("actor_name")?,
            action: event.try_get("action")?,
            from_status: event.try_get("from_status")?,
            to_status: event.try_get("to_status")?,
            reason: event.try_get("reason")?,
            reason_code: event.try_get("reason_code")?,
        });
    }

    let receipt: Option<(Uuid, i64, OffsetDateTime)> = sqlx::query_as(
        "SELECT e.id, (SELECT count(*) FROM notifications n WHERE n.org_id=e.org_id \
         AND n.dedup_key='org_change.sole_holder:'||e.id::text), e.review_due_at \
         FROM org_change_approval_steps s JOIN governed_exceptions e \
           ON e.id=s.sole_holder_exception_id AND e.org_id=s.org_id \
         WHERE s.request_id=$1 ORDER BY s.round DESC, s.step_order DESC LIMIT 1",
    )
    .bind(id)
    .fetch_optional(tx.as_mut())
    .await?;
    let latest_step_decided: Option<OffsetDateTime> = sqlx::query_scalar(
        "SELECT MAX(decided_at) FROM org_change_approval_steps WHERE request_id = $1",
    )
    .bind(id)
    .fetch_one(tx.as_mut())
    .await?;
    Ok(Some(OrgChangeDetail {
        version: console_orgchange_domain::decision_version(
            row.try_get("updated_at")?,
            latest_step_decided,
        ),
        summary,
        proposal,
        preflight,
        approval_steps,
        planned_steps: None,
        settlement_items,
        events,
        sole_holder_decision: None,
        sole_holder_exception: receipt.map(|(id, notice_count, review_due_at)| {
            console_orgchange_domain::SoleHolderException {
                id,
                notice_count,
                review_due_at,
            }
        }),
    }))
}

pub(crate) async fn require_detail(
    tx: Tx<'_, '_>,
    id: Uuid,
) -> Result<OrgChangeDetail, PgOrgChangeError> {
    load_detail(tx, id)
        .await?
        .ok_or_else(|| KernelError::internal("org-change request vanished mid-transaction").into())
}

pub(crate) async fn lock_request(tx: Tx<'_, '_>, id: Uuid) -> Result<RequestRow, PgOrgChangeError> {
    let row = sqlx::query(SELECT_REQUEST_FOR_UPDATE)
        .bind(id)
        .fetch_optional(tx.as_mut())
        .await?
        .ok_or_else(|| KernelError::not_found("org-change request was not found"))?;
    request_row(&row)
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn insert_event(
    tx: Tx<'_, '_>,
    org: OrgId,
    request_id: Uuid,
    actor: UserId,
    action: &str,
    from_status: Option<OrgChangeStatus>,
    to_status: Option<OrgChangeStatus>,
    reason: Option<&str>,
    at: OffsetDateTime,
) -> Result<(), PgOrgChangeError> {
    insert_event_with_code(
        tx,
        org,
        request_id,
        actor,
        action,
        from_status,
        to_status,
        reason,
        None,
        at,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn insert_event_with_code(
    tx: Tx<'_, '_>,
    org: OrgId,
    request_id: Uuid,
    actor: UserId,
    action: &str,
    from_status: Option<OrgChangeStatus>,
    to_status: Option<OrgChangeStatus>,
    reason: Option<&str>,
    reason_code: Option<&str>,
    at: OffsetDateTime,
) -> Result<(), PgOrgChangeError> {
    sqlx::query(
        "INSERT INTO org_change_events \
         (org_id, request_id, actor, action, from_status, to_status, reason, reason_code, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(*org.as_uuid())
    .bind(request_id)
    .bind(*actor.as_uuid())
    .bind(action)
    .bind(from_status.map(OrgChangeStatus::as_db))
    .bind(to_status.map(OrgChangeStatus::as_db))
    .bind(reason)
    .bind(reason_code)
    .bind(at)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Preflight computation (deterministic, in the caller's transaction)
// ---------------------------------------------------------------------------

pub(crate) async fn count_by_uuid(
    tx: Tx<'_, '_>,
    sql: &'static str,
    bind: Uuid,
) -> Result<i64, PgOrgChangeError> {
    Ok(sqlx::query_scalar(sql)
        .bind(bind)
        .fetch_one(tx.as_mut())
        .await?)
}

pub(crate) async fn count_by_text(
    tx: Tx<'_, '_>,
    sql: &'static str,
    bind: &str,
) -> Result<i64, PgOrgChangeError> {
    Ok(sqlx::query_scalar(sql)
        .bind(bind)
        .fetch_one(tx.as_mut())
        .await?)
}

// Preserve the viewer's own references. The wire contract requires UUIDs for
// the requester and event actors even when the account must be concealed.
pub(super) fn conceal_participants(detail: &mut OrgChangeDetail, actor: UserId) {
    let viewer = *actor.as_uuid();
    if detail.summary.drafted_by != viewer {
        detail.summary.drafted_by = Uuid::nil();
    }
    detail.summary.conceal_names();
    for event in &mut detail.events {
        if event.actor != viewer {
            event.actor = Uuid::nil();
            if let Some((decision, _)) = event
                .reason
                .as_deref()
                .and_then(|r| r.split_once(":delegate_for="))
            {
                event.reason = Some(decision.to_owned());
            }
        }
        event.actor_name = None;
    }
    for step in &mut detail.approval_steps {
        step.assigned_user_id = step.assigned_user_id.filter(|id| *id == viewer);
        step.assigned_user_name = None;
        step.assigned_delegate_name = None;
        step.decided_by = step.decided_by.filter(|id| *id == viewer);
        step.decided_by_name = None;
        // A delegate keeps the authority reference for their own decision receipt.
        if step.decided_by != Some(viewer) {
            step.acted_as_delegate_for = step.acted_as_delegate_for.filter(|id| *id == viewer);
        }
        step.acted_as_delegate_for_name = None;
    }
    for item in &mut detail.settlement_items {
        item.done_by = item.done_by.filter(|id| *id == viewer);
        item.done_by_name = None;
    }
}
