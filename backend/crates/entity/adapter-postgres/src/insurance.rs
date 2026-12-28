//! A dated change to a workplace's four-social-insurance relations (insurance
//! PUT): one new revision per listed insurer, in one audited, idempotent transaction.

use std::collections::HashMap;

use console_entity_application::{Actor, InsuranceRevision, Saved, WorkplaceView};
use console_entity_domain::insurance_change::{InsurerChange, validate_insurance_change};
use console_kernel_core::WriteClass;
use console_platform_db::with_audits;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::command::{Outcome, claim, finish};
use crate::workplace::{lock_entity, lock_workplace, one_view};
use crate::workplace_revision::insert_insurance;
use crate::{
    PgEntityError, PgEntityStore, RevisionMeta, Tx, admit, audit, ensure_version,
    revision_envelope, today_kst,
};

impl PgEntityStore {
    /// `expected_version` is the `insurance_version` the client read (0 when the workplace has
    /// none): any insurance change since is 409 `stale_revision`.
    ///
    /// # Errors
    /// Field refusals, `stale_revision`, the phase refusal, or database faults.
    pub async fn revise_insurance(
        &self,
        actor: &Actor,
        id: Uuid,
        rev: InsuranceRevision,
    ) -> Result<Saved<WorkplaceView>, PgEntityError> {
        let actor = actor.clone();
        with_audits(&self.pool, actor.org, move |tx| {
            Box::pin(async move {
                if let Some(done) = claim(tx, &actor, "workplace.insurance", json!({ "id": id, "revision": rev })).await? {
                    let (entity, _, _) = lock_workplace(tx, id).await?;
                    let today = today_kst(tx).await?;
                    let record = one_view(tx, entity, id, today).await?;
                    return Ok((Saved { record, warnings: Vec::new(), change_mode: done.change_mode.unwrap_or_default() }, vec![]));
                }
                let admitted = admit(tx, WriteClass::EntityStructure).await?;
                // The envelope wants expected_version ≥ 1; a workplace with no
                // insurance row yet is read as version 0.
                let mut envelope_rev = rev.clone();
                envelope_rev.expected_version = rev.expected_version.map(|v| v.max(1));
                let env = revision_envelope(&envelope_rev)?;
                let (entity, _, _) = lock_workplace(tx, id).await?;
                lock_entity(tx, entity).await?;
                let current: i32 = sqlx::query_scalar(
                    "SELECT COALESCE(max(version), 0) FROM workplace_insurance_revisions WHERE workplace_id = $1",
                )
                .bind(id)
                .fetch_one(tx.as_mut())
                .await?;
                ensure_version(rev.expected_version.unwrap_or_default(), current)?;
                let before = in_force(tx, id, env.effective_from).await?;
                let rows = (rev.input.insurers.iter())
                    .map(|change| {
                        let on_file = change.insurer().and_then(|i| before.get(i.as_str()));
                        change.over(on_file, env.effective_from)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let drafts = validate_insurance_change(id, &rows)?;
                // One on file stays, whatever became of it since; only one the change names is checked.
                let mains: Vec<Uuid> = rev.input.insurers.iter().filter_map(InsurerChange::main_workplace).collect();
                let main_elsewhere: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM workplaces w WHERE w.id = ANY($1) AND (w.legal_entity_id <> $2 OR w.voided_at IS NOT NULL))",
                )
                .bind(mains)
                .bind(entity)
                .fetch_one(tx.as_mut())
                .await?;
                if main_elsewhere {
                    return Err(console_entity_domain::Refusal::field("main_workplace_id", "workplace_of_other_entity").into());
                }
                for draft in &drafts {
                    let meta = RevisionMeta {
                        // One number for the whole change, so the newest version rises with every one of them.
                        version: current + 1,
                        effective_from: env.effective_from,
                        reason_code: env.reason.clone().into(),
                        admitted,
                        actor: &actor,
                        payload: serde_json::to_value(draft)?,
                    };
                    insert_insurance(tx, id, draft, &meta).await?;
                }
                let insurers: Vec<&str> = drafts.iter().map(|d| d.insurer.as_str()).collect();
                let event = audit(&actor, "workplace.insurance.revise", "workplace", id, admitted,
                    json!({ "insurers": insurers, "effective_from": env.effective_from.to_string(), "reason_code": env.reason }))?;
                finish(tx, &actor, &Outcome { target: Some(id), change_mode: Some(admitted.mode.as_str().into()), count: None }).await?;
                let today = today_kst(tx).await?;
                let record = one_view(tx, entity, id, today).await?;
                Ok((Saved { record, warnings: Vec::new(), change_mode: admitted.mode.as_str().into() }, vec![event]))
            })
        })
        .await
    }
}

/// Each insurer's row in force on `on`, its columns by name; where its first row starts later,
/// that first row, as the reads show it.
async fn in_force(
    tx: &mut Tx<'_>,
    workplace: Uuid,
    on: time::Date,
) -> Result<HashMap<String, Map<String, Value>>, PgEntityError> {
    let rows: Vec<(String, sqlx::types::Json<Map<String, Value>>)> = sqlx::query_as(
        "SELECT DISTINCT ON (insurer) insurer, to_jsonb(r) FROM workplace_insurance_revisions r \
         WHERE workplace_id = $1 ORDER BY insurer, effective_from > $2, abs(effective_from - $2), version DESC",
    )
    .bind(workplace)
    .bind(on)
    .fetch_all(tx.as_mut())
    .await?;
    Ok(rows
        .into_iter()
        .map(|(insurer, row)| (insurer, row.0))
        .collect())
}
