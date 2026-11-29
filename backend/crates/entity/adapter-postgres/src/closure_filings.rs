// SPDX-License-Identifier: LicenseRef-Proprietary
//! Work on an establishment's captured closure filings. A withdrawn filing keeps its evidence.
use console_entity_application::Actor;
use console_entity_domain::Refusal;
use console_kernel_core::WriteClass;
use console_platform_db::{with_audits, with_org_conn};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::command::{Outcome, claim, finish};
use crate::{PgEntityError, PgEntityStore, Tx, admit, audit};

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FilingAction {
    Claim,
    ConfirmDeadline,
    Filed,
    NotRequired,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FilingUpdate {
    pub filing_id: Uuid,
    pub expected_version: i32,
    pub action: FilingAction,
    pub due_on: Option<String>,
    pub evidence_reference: Option<String>,
}

impl FilingUpdate {
    fn evidence(&self) -> Result<Option<&str>, Refusal> {
        let reference = self.evidence_reference.as_deref().map(str::trim);
        match (&self.action, reference) {
            (FilingAction::Filed | FilingAction::NotRequired, Some(s))
                if !s.is_empty() && s.chars().count() <= 200 =>
            {
                Ok(Some(s))
            }
            (FilingAction::Claim | FilingAction::ConfirmDeadline, None) => Ok(None),
            _ => Err(Refusal::field("evidence_reference", "invalid_value")),
        }
    }

    fn due(&self) -> Result<Option<time::Date>, Refusal> {
        match (&self.action, &self.due_on) {
            (FilingAction::ConfirmDeadline, Some(s)) => {
                time::Date::parse(s, time::macros::format_description!("[year]-[month]-[day]"))
                    .map(Some)
                    .map_err(|_| Refusal::field("due_on", "invalid_date"))
            }
            (FilingAction::ConfirmDeadline, None) => Err(Refusal::field("due_on", "required")),
            (_, None) => Ok(None),
            (_, Some(_)) => Err(Refusal::field("due_on", "not_applicable")),
        }
    }
}

async fn check_scope(tx: &mut Tx<'_>, actor: &Actor, workplace: Uuid) -> Result<(), PgEntityError> {
    let visible: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM workplaces WHERE id=$1 AND voided_at IS NULL
          AND ($2::uuid[] IS NULL OR id=ANY($2) OR legal_entity_id=ANY($2)))",
    )
    .bind(workplace)
    .bind(actor.scope.granted())
    .fetch_one(tx.as_mut())
    .await?;
    if !visible {
        return Err(Refusal::not_found("workplace_not_found").into());
    }
    Ok(())
}

async fn list(tx: &mut Tx<'_>, workplace: Uuid) -> Result<Value, PgEntityError> {
    let items: Vec<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(row) FROM (SELECT f.id,f.kind,f.closed_on,f.source_record_id,
            CASE f.kind
             WHEN 'NTS_AMEND' THEN 'https://www.law.go.kr/LSW/lsLinkCommonInfo.do?chrClsCd=010202&lsJoLnkSeq=1032488521'
             WHEN 'NPS' THEN 'https://www.nps.or.kr/pnsinfo/ntpsklg/getOHAF0006M0.do?menuId=MN24001107'
             WHEN 'NHIS' THEN 'https://www.law.go.kr/lsLinkCommonInfo.do?lsJoLnkSeq=1031508015'
             WHEN 'EI' THEN 'https://www.law.go.kr/LSW/lsLawLinkInfo.do?chrClsCd=010202&lsJoLnkSeq=900109411'
             WHEN 'IACI' THEN 'https://www.law.go.kr/LSW/lsLawLinkInfo.do?chrClsCd=010202&lsJoLnkSeq=900109411'
             ELSE 'https://www.nts.go.kr/nts/cm/cntnts/cntntsView.do?cntntsId=7780&mi=2371' END AS source_url,
            f.owner_user_id,a.display_name AS owner_name,f.confirmed_due_on,f.resolution,
            f.evidence_reference,f.resolved_at,f.resolved_by,f.withdrawn_at,f.version
          FROM workplace_closure_filings f LEFT JOIN person_accounts_current a ON a.org_id=f.org_id AND a.id=f.owner_user_id
          WHERE f.workplace_id=$1
          ORDER BY (f.withdrawn_at IS NOT NULL),f.withdrawn_at DESC,f.kind,f.id) row"
    ).bind(workplace).fetch_all(tx.as_mut()).await?;
    Ok(json!({ "items": items }))
}

impl PgEntityStore {
    /// Read current and withdrawn filings within the caller's workplace scope.
    ///
    /// # Errors
    /// Returns a scope-safe not-found or a database error.
    pub async fn closure_filings(
        &self,
        actor: &Actor,
        workplace: Uuid,
    ) -> Result<Value, PgEntityError> {
        let actor = actor.clone();
        with_org_conn(&self.pool, actor.org, move |tx| {
            Box::pin(async move {
                check_scope(tx, &actor, workplace).await?;
                list(tx, workplace).await
            })
        })
        .await
    }

    /// Apply one version-pinned checklist action. Receipts and documented exemptions are final
    /// for this entry; closing on a corrected date creates a new checklist while retaining history.
    ///
    /// # Errors
    /// Invalid or stale actions, missing entries, phase refusals, or database faults.
    pub async fn update_closure_filing(
        &self,
        actor: &Actor,
        workplace: Uuid,
        input: FilingUpdate,
    ) -> Result<Value, PgEntityError> {
        let actor = actor.clone();
        with_audits(&self.pool, actor.org, move |tx| {
            Box::pin(async move {
                check_scope(tx, &actor, workplace).await?;
                let action = "workplace.closure_filing";
                let request = json!({ "workplace": workplace, "input": input });
                if claim(tx, &actor, action, request).await?.is_some() {
                    return Ok((list(tx, workplace).await?, vec![]));
                }
                let reference = input.evidence()?;
                let due = input.due()?;
                let admitted = admit(tx, WriteClass::EntityStructure).await?;
                // Take locks in the close/correct/reopen transaction's order.
                crate::workplace::lock_workplace(tx, workplace).await?;
                let (kind, closed_on, version, editable): (String, time::Date, i32, bool) =
                    sqlx::query_as(
                        "SELECT kind, closed_on, version, withdrawn_at IS NULL AND resolution IS NULL
                         FROM workplace_closure_filings WHERE workplace_id=$1 AND id=$2 FOR UPDATE",
                    )
                    .bind(workplace)
                    .bind(input.filing_id)
                    .fetch_optional(tx.as_mut())
                    .await?
                    .ok_or_else(|| Refusal::not_found("closure_filing_not_found"))?;
                if !editable || version != input.expected_version {
                    return Err(Refusal::conflict(
                        "closure_filing_changed", "Refresh the filing before changing it",
                    ).into());
                }
                if due.is_some_and(|d| d < closed_on || kind.starts_with("NTS_")) {
                    return Err(Refusal::field("due_on", "not_applicable").into());
                }
                let resolution = match input.action {
                    FilingAction::Filed => Some("FILED"),
                    FilingAction::NotRequired => Some("NOT_REQUIRED"),
                    _ => None,
                };
                sqlx::query(
                    "UPDATE workplace_closure_filings SET
                        owner_user_id=CASE WHEN $3 OR owner_user_id IS NULL THEN $4 ELSE owner_user_id END,
                        confirmed_due_on=COALESCE($5,confirmed_due_on), resolution=$6, evidence_reference=$7,
                        resolved_by=CASE WHEN $6::text IS NOT NULL THEN $4 END,
                        resolved_at=CASE WHEN $6::text IS NOT NULL THEN now() END, version=version+1
                     WHERE id=$1 AND workplace_id=$2",
                )
                .bind(input.filing_id)
                .bind(workplace)
                .bind(matches!(input.action, FilingAction::Claim))
                .bind(*actor.user.as_uuid())
                .bind(due)
                .bind(resolution)
                .bind(reference)
                .execute(tx.as_mut())
                .await?;
                let event = audit(&actor, action, "workplace", workplace, admitted, json!({
                    "filing_id": input.filing_id, "kind": kind, "action": input.action,
                    "confirmed_due_on": input.due_on, "version": version + 1
                }))?;
                finish(tx, &actor, &Outcome { target: Some(workplace), ..Outcome::default() }).await?;
                Ok((list(tx, workplace).await?, vec![event]))
            })
        }).await
    }
}
