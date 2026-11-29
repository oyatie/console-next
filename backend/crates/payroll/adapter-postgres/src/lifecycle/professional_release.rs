// SPDX-License-Identifier: LicenseRef-Proprietary
mod proof;
pub(crate) mod status;
use super::{LifecycleError as Error, RunHead, parse_release_gate, run_head};
use console_payroll_domain::{payroll_sources_verified_on, validate_release_gate};
pub use proof::verify_release;
use proof::{applicable, original};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

time::serde::format_description!(iso_date, Date, "[year]-[month]-[day]");

#[derive(Serialize, Deserialize)]
#[serde(
    tag = "action",
    rename_all = "SCREAMING_SNAKE_CASE",
    deny_unknown_fields
)]
pub enum Review {
    Propose {
        expected_revision: i32,
        calculation_version: i32,
        #[serde(with = "iso_date")]
        pay_date: Date,
        evidence_code: String,
        gate: Value,
    },
    Approve {
        proposal_id: Uuid,
        matches_professional_record: bool,
        observed_sha256: String,
    },
    Reject {
        proposal_id: Uuid,
        reason: String,
    },
}

#[derive(sqlx::FromRow)]
struct Receipt {
    id: Uuid,
    revision: i32,
    action: String,
    proposal_id: Option<Uuid>,
    actor_id: Uuid,
    evidence_copy_id: Uuid,
    pay_date: Date,
    calculation_version: i32,
    gate: Value,
    reason: Option<String>,
    evidence_code: String,
    recorded_at: time::OffsetDateTime,
}

const RECEIPT: &str = "SELECT r.*,e.code AS evidence_code FROM payroll_release_validations r
 JOIN docs_evidence_copies c ON (c.id,c.org_id)=(r.evidence_copy_id,r.org_id)
 JOIN docs_evidence_objects e ON (e.id,e.org_id)=(c.evidence_object_id,c.org_id)
 WHERE r.run_id=$1 ORDER BY r.revision DESC LIMIT 1";

async fn latest(tx: &mut Transaction<'_, Postgres>, run: Uuid) -> Result<Option<Receipt>, Error> {
    Ok(sqlx::query_as(RECEIPT)
        .bind(run)
        .fetch_optional(tx.as_mut())
        .await?)
}

async fn version(tx: &mut Transaction<'_, Postgres>, run: Uuid) -> Result<Option<i32>, Error> {
    Ok(sqlx::query_scalar(
        "SELECT max(version) FROM payroll_current_line_calculations WHERE run_id=$1",
    )
    .bind(run)
    .fetch_one(tx.as_mut())
    .await?)
}

pub async fn read(
    tx: &mut Transaction<'_, Postgres>,
    run: Uuid,
    actor: Uuid,
) -> Result<Value, Error> {
    let head = run_head(tx, run, false).await?.ok_or(Error::NotFound)?;
    let calc = version(tx, run).await?;
    let date = head.pay_date.unwrap_or(head.period_end);
    let receipt = latest(tx, run).await?;
    let legacy = receipt.is_none() && head.legal_basis.get("release_gate").is_some();
    let latest = receipt.map(|r| json!({
        "id": r.id,
        "revision": r.revision,
        "action": r.action,
        "proposal_id": r.proposal_id,
        "evidence_code": r.evidence_code,
        "evidence_copy_id": r.evidence_copy_id,
        "pay_date": r.pay_date.to_string(),
        "calculation_version": r.calculation_version,
        "gate": r.gate,
        "reason": r.reason,
        "recorded_at": r.recorded_at.format(&time::format_description::well_known::Rfc3339).ok(),
        "can_review": r.action == "PROPOSE" && r.actor_id != actor
            && Some(r.calculation_version) == calc && r.pay_date == date
    }));
    Ok(
        json!({"latest":latest,"pay_date":date.to_string(),"calculation_version":calc,"legacy_record":legacy,
        "rate_table_version":format!("statutory-rates-{}",payroll_sources_verified_on())}),
    )
}

pub async fn apply(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    actor: Uuid,
    run: Uuid,
    key: Uuid,
    cmd: Review,
) -> Result<(Uuid, bool), Error> {
    let head = run_head(tx, run, true).await?.ok_or(Error::NotFound)?;
    let material =
        serde_json::to_vec(&cmd).map_err(|_| Error::Validation("invalid review request".into()))?;
    let fingerprint: String = Sha256::digest(material)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let replay: Option<(Uuid, Uuid, String)> = sqlx::query_as(
        "SELECT id,actor_id,request_sha256 FROM payroll_release_validations WHERE run_id=$1 AND request_id=$2"
    ).bind(run).bind(key).fetch_optional(tx.as_mut()).await?;
    if let Some((id, owner, previous)) = replay {
        return if owner == actor && previous == fingerprint {
            Ok((id, false))
        } else {
            Err(Error::InvalidState("review key already used".into()))
        };
    }
    if !matches!(
        head.status.as_str(),
        "CALCULATED" | "SUBMITTED" | "APPROVED" | "DISBURSEMENT_SCHEDULED" | "PAID"
    ) {
        return Err(Error::InvalidState(
            "a calculated run is required for professional validation".into(),
        ));
    }
    let prior = latest(tx, run).await?;
    let revision = prior.as_ref().map_or(0, |r| r.revision);
    let (action, parent, copy, date, calc, gate, reason) = match cmd {
        Review::Propose {
            expected_revision,
            calculation_version,
            pay_date,
            evidence_code,
            gate,
        } => {
            if revision != expected_revision {
                return Err(Error::InvalidState(
                    "a newer professional review exists".into(),
                ));
            }
            let digest = applicable(tx, &head, calculation_version, pay_date, &gate).await?;
            let copy = original(tx, evidence_code.trim(), &digest).await?;
            (
                "PROPOSE",
                None,
                copy,
                pay_date,
                calculation_version,
                gate,
                None,
            )
        }
        cmd => {
            let (target, action, reason, observed) = match cmd {
                Review::Approve {
                    proposal_id,
                    matches_professional_record: true,
                    observed_sha256,
                } => (proposal_id, "APPROVE", None, Some(observed_sha256)),
                Review::Reject { proposal_id, reason }
                    if (1..=2000).contains(&reason.trim().chars().count()) =>
                {
                    (proposal_id, "REJECT", Some(reason.trim().to_owned()), None)
                }
                _ => return Err(Error::Validation(
                    "confirm the independent professional record comparison or give a rejection reason".into()
                )),
            };
            let p = prior
                .filter(|r| r.id == target && r.action == "PROPOSE")
                .ok_or_else(|| {
                    Error::InvalidState("the selected proposal is no longer pending".into())
                })?;
            if p.actor_id == actor {
                return Err(Error::InvalidState(
                    "a different payroll reviewer must check the professional record".into(),
                ));
            }
            if action == "APPROVE" {
                let digest =
                    applicable(tx, &head, p.calculation_version, p.pay_date, &p.gate).await?;
                if observed.as_deref() != Some(digest.as_str())
                    || original(tx, &p.evidence_code, &digest).await? != p.evidence_copy_id
                {
                    return Err(Error::LegalGate(
                        "the original evidence copy changed".into(),
                    ));
                }
                sqlx::query("UPDATE payroll_draft_runs SET legal_basis=jsonb_set(legal_basis,'{release_gate}',$2,true) WHERE id=$1")
                    .bind(run).bind(&p.gate).execute(tx.as_mut()).await?;
            }
            (
                action,
                Some(target),
                p.evidence_copy_id,
                p.pay_date,
                p.calculation_version,
                p.gate,
                reason,
            )
        }
    };
    let id=sqlx::query_scalar("INSERT INTO payroll_release_validations
        (org_id,run_id,revision,action,proposal_id,evidence_copy_id,pay_date,calculation_version,gate,reason,actor_id,request_id,request_sha256)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13) RETURNING id")
        .bind(org).bind(run).bind(revision+1).bind(action).bind(parent).bind(copy).bind(date).bind(calc).bind(gate).bind(reason)
        .bind(actor).bind(key).bind(fingerprint).fetch_one(tx.as_mut()).await?;
    Ok((id, true))
}
