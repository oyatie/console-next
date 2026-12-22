// SPDX-License-Identifier: LicenseRef-Proprietary
//! What each act does in a batch: its checks for the whole batch, the act on one person, and the outcomes written back.

use console_kernel_core::AuditEvent;
use console_platform_authz::{Feature, Principal};
use serde_json::Value;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::BulkAct;
use crate::HrError;
use crate::lifecycle::action_refusals::require_tenant_permissions;

/// The act's checks for the whole batch, before any person, the submitter's authority among them: a refusal here
/// concerns everyone left, not one person.
pub(super) async fn open_batch(
    act: BulkAct,
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    params: &Value,
) -> Result<(), HrError> {
    let org = *principal.org_id.as_uuid();
    match act {
        BulkAct::SetupDelete => {
            // The submitter's grants as they stand now, not as they stood at submit.
            require_tenant_permissions(tx, principal, &[Feature::EmployeeDirectoryManage])
                .await
                .map_err(|mut error| {
                    error.message =
                        "the submitter's grants no longer cover cancelling registrations; \
                         the people not reached were left as they were"
                            .to_owned();
                    error
                })?;
            crate::registration_void::open_setup_delete_batch(tx, org).await
        }
        BulkAct::Exit => {
            crate::exits::bulk_report_job::open_exit_batch(tx, principal, params).await
        }
    }
}

/// Tries the server gets at one person before their failure is final; a refusal (4xx) is final at once.
const MAX_ATTEMPTS: i32 = 3;

/// The act applied to a batch of people, each with the number of times the server failed on them before: each
/// person's outcome and the events to write.
pub(super) async fn apply_batch(
    act: BulkAct,
    tx: &mut Transaction<'_, Postgres>,
    (principal, params): (&Principal, &Value),
    people: Vec<(Uuid, i32)>,
) -> Result<(Outcomes, Vec<AuditEvent>), HrError> {
    match act {
        BulkAct::Exit => exits_by_halves(tx, (principal, params), people).await,
        BulkAct::SetupDelete => each_person(act, tx, principal, people).await,
    }
}

/// Exits are reported a whole batch at once. A part that fails is rolled back and split in two, each half reported
/// on its own, down to one person, whose failure is then theirs alone: a person the server fails on costs a few
/// tries of the people around them, and the rest of the batch is reported.
async fn exits_by_halves(
    tx: &mut Transaction<'_, Postgres>,
    (principal, params): (&Principal, &Value),
    people: Vec<(Uuid, i32)>,
) -> Result<(Outcomes, Vec<AuditEvent>), HrError> {
    let mut outcomes = Outcomes::default();
    let mut events = Vec::with_capacity(people.len() + 2);
    let mut parts = vec![people];
    while let Some(mut part) = parts.pop() {
        sqlx::query("SAVEPOINT bulk_job_part")
            .execute(tx.as_mut())
            .await?;
        let ids: Vec<Uuid> = part.iter().map(|(id, _)| *id).collect();
        // A part whose savepoint cannot be released failed too: something in it left the transaction aborted.
        let answer =
            match crate::exits::bulk_report_job::report_exits(tx, principal, params, &ids).await {
                Ok(answer) => sqlx::query("RELEASE SAVEPOINT bulk_job_part")
                    .execute(tx.as_mut())
                    .await
                    .map(|_| answer)
                    .map_err(HrError::from),
                Err(error) => Err(error),
            };
        match answer {
            Ok((results, reported)) => {
                events.extend(reported);
                for result in results {
                    match result.code {
                        None if result.ok => outcomes.push(result.employee_id, "done", None, None),
                        code => outcomes.push(
                            result.employee_id,
                            "refused",
                            Some(safe_code(code.as_deref().unwrap_or(""), "refused")),
                            result.message,
                        ),
                    }
                }
            }
            Err(error) => {
                sqlx::query("ROLLBACK TO SAVEPOINT bulk_job_part")
                    .execute(tx.as_mut())
                    .await?;
                sqlx::query("RELEASE SAVEPOINT bulk_job_part")
                    .execute(tx.as_mut())
                    .await?;
                if let [(id, attempts)] = part[..] {
                    failed_person(&mut outcomes, (id, attempts), error);
                } else {
                    let right = part.split_off(part.len() / 2);
                    parts.push(right);
                    parts.push(part);
                }
            }
        }
    }
    Ok((outcomes, events))
}

/// A person the act failed on: a refusal (4xx) is final, any other failure leaves them pending until the third.
fn failed_person(outcomes: &mut Outcomes, (id, attempts): (Uuid, i32), error: HrError) {
    if error.status.is_client_error() {
        outcomes.push(
            id,
            "refused",
            Some(safe_code(error.code, "refused")),
            Some(error.message),
        );
    } else if attempts + 1 < MAX_ATTEMPTS {
        // Passing trouble (a deadlock, a lost lock, a timeout): this person is tried again later.
        tracing::info!(code = error.code, "a bulk job retries one person");
        outcomes.push(id, "pending", None, None);
    } else {
        tracing::warn!(code = error.code, "a bulk job failed on one person");
        outcomes.push(
            id,
            "failed",
            Some(safe_code(error.code, "failed")),
            Some("the server failed on this person; nothing was changed for them".to_owned()),
        );
    }
}

/// One person at a time, each under a savepoint: a refusal is final, any other failure leaves the person pending
/// until the third.
async fn each_person(
    act: BulkAct,
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    people: Vec<(Uuid, i32)>,
) -> Result<(Outcomes, Vec<AuditEvent>), HrError> {
    let mut outcomes = Outcomes::default();
    let mut events = Vec::with_capacity(people.len() + 2);
    for (id, attempts) in people {
        sqlx::query("SAVEPOINT bulk_job_item")
            .execute(tx.as_mut())
            .await?;
        match apply_one(act, tx, principal, id).await {
            Ok(applied) => {
                sqlx::query("RELEASE SAVEPOINT bulk_job_item")
                    .execute(tx.as_mut())
                    .await?;
                events.extend(applied);
                outcomes.push(id, "done", None, None);
            }
            Err(error) => {
                // This person's writes go; everyone else's in the batch stay.
                sqlx::query("ROLLBACK TO SAVEPOINT bulk_job_item")
                    .execute(tx.as_mut())
                    .await?;
                sqlx::query("RELEASE SAVEPOINT bulk_job_item")
                    .execute(tx.as_mut())
                    .await?;
                failed_person(&mut outcomes, (id, attempts), error);
            }
        }
    }
    Ok((outcomes, events))
}

/// The act applied to one person inside the batch's transaction; a 4xx is that person's refusal.
async fn apply_one(
    act: BulkAct,
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    id: Uuid,
) -> Result<Vec<AuditEvent>, HrError> {
    match act {
        BulkAct::SetupDelete => crate::registration_void::setup_delete_one(tx, principal, id)
            .await
            .map(|event| vec![event]),
        // Exits go by halves of the batch (`exits_by_halves`), never a person at a time.
        BulkAct::Exit => Err(HrError::internal("an exit is reported with its batch")),
    }
}

/// A code the outcome row can hold: the error's own, or `fallback` for one outside the stable code alphabet.
pub(super) fn safe_code(code: &str, fallback: &'static str) -> String {
    let stable = code.len() <= 80
        && code.starts_with(|c: char| c.is_ascii_lowercase())
        && code
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if stable { code } else { fallback }.to_owned()
}

#[derive(Default)]
pub(super) struct Outcomes {
    pub(super) ids: Vec<Uuid>,
    pub(super) states: Vec<&'static str>,
    pub(super) codes: Vec<Option<String>>,
    pub(super) messages: Vec<Option<String>>,
}

impl Outcomes {
    pub(super) fn push(
        &mut self,
        id: Uuid,
        state: &'static str,
        code: Option<String>,
        message: Option<String>,
    ) {
        self.ids.push(id);
        self.states.push(state);
        self.codes.push(code);
        self.messages.push(message);
    }

    pub(super) fn count(&self, state: &str) -> i32 {
        i32::try_from(self.states.iter().filter(|s| **s == state).count()).unwrap_or(i32::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::safe_code;

    #[test]
    fn an_outcome_keeps_a_stable_code_and_replaces_any_other() {
        assert_eq!(safe_code("account_linked", "refused"), "account_linked");
        assert_eq!(safe_code("Bad.Code", "refused"), "refused");
        assert_eq!(safe_code("", "failed"), "failed");
    }
}
