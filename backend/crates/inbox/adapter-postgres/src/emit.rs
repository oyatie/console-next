// SPDX-License-Identifier: LicenseRef-Proprietary
//! Transaction-aware delivery for composite, audited commands.
use super::*;
use console_kernel_core::{AuditEvent, UserId};
use sqlx::Transaction;
use std::collections::HashMap;

/// Insert the documents, in one statement however many there are, and return each with its audit for
/// the caller's `with_audits` batch, in the order of the commands.
/// The caller must arm tenant RLS and commit the returned audits atomically.
/// Deduplicated deliveries return the existing document without another audit.
pub async fn emit_inbox_docs_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    commands: Vec<EmitInboxDocCommand>,
) -> Result<Vec<(InboxDocSummary, Option<AuditEvent>)>, PgInboxError> {
    let commands = commands.into_iter().map(|c| (InboxDocId::new(), c));
    emit_with_ids_in_tx(tx, org, commands.collect()).await
}

pub(super) async fn emit(
    store: &PgInboxStore,
    command: EmitInboxDocCommand,
) -> Result<InboxDocSummary, PgInboxError> {
    let org = current_org().map_err(KernelError::from)?;
    let recipient = command.recipient;
    let key = command.dedup_key.clone();
    if let Some(lookup) = key.clone()
        && let Some(existing) = with_org_conn(&store.pool, org, move |tx| {
            Box::pin(async move { find_by_dedup_in_tx(tx, &[(recipient, &lookup)]).await })
        })
        .await?
        .into_values()
        .next()
    {
        return Ok(existing);
    }
    let id = InboxDocId::new();
    let event = emit_event(org, id, &command)?;
    let inserted = with_audit(&store.pool, event, move |tx| {
        Box::pin(async move {
            match emit_with_ids_in_tx(tx, org, vec![(id, command)])
                .await?
                .pop()
            {
                Some((summary, Some(_))) => Ok(summary),
                _ => Err(PgInboxError::Dedup),
            }
        })
    })
    .await;
    match inserted {
        Err(PgInboxError::Dedup) => {
            with_org_conn(&store.pool, org, move |tx| {
                Box::pin(async move {
                    let key = [(recipient, key.as_deref().unwrap_or_default())];
                    let found = find_by_dedup_in_tx(tx, &key).await?;
                    found.into_values().next().ok_or_else(lost_document)
                })
            })
            .await
        }
        result => result,
    }
}

async fn emit_with_ids_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    commands: Vec<(InboxDocId, EmitInboxDocCommand)>,
) -> Result<Vec<(InboxDocSummary, Option<AuditEvent>)>, PgInboxError> {
    let documents: Vec<_> = commands
        .iter()
        .map(|(id, command)| {
            serde_json::json!({
                "id": id.as_uuid(),
                "recipient_user_id": command.recipient.as_uuid(),
                "kind": command.doc.kind.as_str(),
                "notice_type": command.doc.notice_type,
                "title": command.doc.title,
                "payload": command.doc.payload,
                "legal_basis": command.doc.legal_basis,
                "source_kind": command.doc.source_kind,
                "source_id": command.doc.source_id,
                "dedup_key": command.dedup_key,
            })
        })
        .collect();
    let inserted = sqlx::query(concat!(
        "INSERT INTO inbox_docs (
            id, org_id, recipient_user_id, kind, notice_type, title,
            payload, legal_basis, source_kind, source_id, dedup_key
         ) SELECT id, $1, recipient_user_id, kind, notice_type, title,
            payload, legal_basis, source_kind, source_id, dedup_key
         FROM jsonb_to_recordset($2) AS n(
            id uuid, recipient_user_id uuid, kind text, notice_type text, title text,
            payload jsonb, legal_basis text, source_kind text, source_id text, dedup_key text)
         ON CONFLICT (org_id, recipient_user_id, dedup_key)
             WHERE dedup_key IS NOT NULL DO NOTHING
         RETURNING ",
        inbox_columns!()
    ))
    .bind(org.as_uuid())
    .bind(serde_json::Value::Array(documents))
    .fetch_all(tx.as_mut())
    .await?;
    let mut inserted = inserted
        .iter()
        .map(|row| summary_from_row(row).map(|summary| (summary.id, summary)))
        .collect::<Result<HashMap<_, _>, _>>()?;
    let repeated: Vec<_> = commands
        .iter()
        .filter(|(id, _)| !inserted.contains_key(id))
        .filter_map(|(_, command)| Some((command.recipient, command.dedup_key.as_deref()?)))
        .collect();
    let existing = find_by_dedup_in_tx(tx, &repeated).await?;
    commands
        .iter()
        .map(|(id, command)| {
            if let Some(summary) = inserted.remove(id) {
                return Ok((summary, Some(emit_event(org, *id, command)?)));
            }
            let key = (
                command.recipient,
                command.dedup_key.clone().unwrap_or_default(),
            );
            let summary = existing.get(&key).cloned().ok_or_else(lost_document)?;
            Ok((summary, None))
        })
        .collect()
}

fn lost_document() -> PgInboxError {
    KernelError::internal("dedup conflict but no existing inbox document").into()
}

async fn find_by_dedup_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    keys: &[(UserId, &str)],
) -> Result<HashMap<(UserId, String), InboxDocSummary>, PgInboxError> {
    if keys.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query(concat!(
        "SELECT dedup_key, ",
        inbox_columns!(),
        " FROM inbox_docs WHERE (recipient_user_id, dedup_key) IN
          (SELECT * FROM unnest($1::uuid[], $2::text[]))"
    ))
    .bind(keys.iter().map(|k| *k.0.as_uuid()).collect::<Vec<_>>())
    .bind(keys.iter().map(|k| k.1).collect::<Vec<_>>())
    .fetch_all(tx.as_mut())
    .await?;
    rows.iter()
        .map(|row| {
            let summary = summary_from_row(row)?;
            let key: String = row.try_get("dedup_key")?;
            Ok(((summary.recipient_user_id, key), summary))
        })
        .collect()
}

fn emit_event(
    org: OrgId,
    id: InboxDocId,
    command: &EmitInboxDocCommand,
) -> Result<AuditEvent, PgInboxError> {
    Ok(inbox_doc_audit_event(
        "inbox_doc.emit",
        command.actor,
        id,
        command.trace.clone(),
        command.occurred_at,
    )?
    .with_org(org)
    .with_snapshots(
        None,
        Some(serde_json::json!({
            "kind": command.doc.kind.as_str(),
            "notice_type": command.doc.notice_type,
            "recipient_user_id": command.recipient.as_uuid(),
        })),
    ))
}
