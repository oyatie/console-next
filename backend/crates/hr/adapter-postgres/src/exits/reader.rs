// SPDX-License-Identifier: LicenseRef-Proprietary
//! What of somebody's exit a reader is shown, decided for the person it is about, on every door that
//! answers with an exit case or an exit in the history. The dismissal notice and the leave periods need
//! the right that keeps the record or confirms the exit; the settlement's amounts the right that writes
//! them, from a workplace upwards.
use console_platform_authz::{
    Feature, Principal,
    access::exit::{EXIT_EVENTS, ExitPart, REASON_READERS},
};
use sqlx::{Postgres, Transaction};
use std::collections::HashMap;
use uuid::Uuid;

use super::settling::{below_workplace, offer};
use super::types::EmployeeExitCaseResponse;
use crate::HrError;
use crate::authz::{
    HrCaseFacts, HrReach, Tier, authorize_hr_scoped_write, holds_scoped, hr_reach_in,
    people_in_reach,
};
use crate::lifecycle::types::EmployeeLifecycleEventResponse;
use crate::own_record::{OwnRecord, own_record_decisions_many};

/// What a reader is shown of one person's exit.
struct Shown {
    part: ExitPart,
    /// What the settlement pays.
    amounts: bool,
}

/// The rights that open something of an exit, by the people of a page each is held over.
#[derive(Default)]
struct Held {
    by: HashMap<Feature, Vec<Uuid>>,
    own: HrCaseFacts,
}

impl Held {
    async fn load(
        tx: &mut Transaction<'_, Postgres>,
        principal: &Principal,
        people: &[Uuid],
    ) -> Result<Self, HrError> {
        if people.is_empty() {
            return Ok(Self::default());
        }
        let own = HrCaseFacts::load(tx, *principal.user_id.as_uuid(), people).await?;
        let mut by = HashMap::new();
        let mut asked: Vec<(HrReach, Vec<Uuid>)> = Vec::new();
        for feature in REASON_READERS {
            let Ok(reach) = hr_reach_in(principal, feature, Tier::Branch) else {
                continue;
            };
            // The levels of one line are held at the same places: they are asked about once.
            let at = match asked.iter().position(|(known, _)| *known == reach) {
                Some(at) => at,
                None => {
                    let over = people_in_reach(tx, &reach, people).await?;
                    asked.push((reach, over));
                    asked.len() - 1
                }
            };
            by.insert(feature, asked[at].1.clone());
        }
        let settles = Feature::ExitSettlementManage;
        if let Some(over) = by.get_mut(&settles) {
            // Amounts are read from a workplace upwards, never through a department.
            let below = below_workplace(tx, principal, settles, people).await?;
            over.retain(|person| !below.contains(person));
        }
        Ok(Self { by, own })
    }

    fn over(&self, feature: Feature, person: Uuid) -> bool {
        let people = self.by.get(&feature);
        people.is_some_and(|people| people.contains(&person))
    }
}

/// On which of the reader's own records they are the only one who holds a right.
async fn only_holder(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    own: &[Uuid],
) -> Result<Vec<(Feature, Uuid)>, HrError> {
    let mut alone = Vec::new();
    if !principal.is_tenant_ops {
        return Ok(alone);
    }
    let (org, actor) = (principal.org_id, principal.user_id);
    for feature in REASON_READERS {
        let decided = own_record_decisions_many(tx, org, actor, own, feature).await?;
        for (person, decision) in decided {
            if decision == OwnRecord::SoleHolderOps {
                alone.push((feature, person));
            }
        }
    }
    Ok(alone)
}

/// The cases as `principal` reads them; every case that leaves the server passes here.
/// # Errors
/// The people's places could not be read.
pub async fn shown(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    mut cases: Vec<EmployeeExitCaseResponse>,
) -> Result<Vec<EmployeeExitCaseResponse>, HrError> {
    let people: Vec<Uuid> = cases.iter().map(|case| case.employee_id).collect();
    let held = Held::load(tx, principal, &people).await?;
    let own = |id: &Uuid| held.own.is_own(*id);
    let own: Vec<Uuid> = people.into_iter().filter(own).collect();
    let alone = only_holder(tx, principal, &own).await?;
    for case in &mut cases {
        let person = case.employee_id;
        let (own, branch) = (own.contains(&person), case.branch_id);
        let alone = |feature| alone.contains(&(feature, person));
        let there = |feature| authorize_hr_scoped_write(principal, feature, branch).is_ok();
        let acts = |feature| {
            if holds_scoped(principal, feature) {
                held.over(feature, person)
            } else {
                there(feature)
            }
        };
        offer(&mut case.next_actions, own, acts, alone);
        // A case stays readable from the place that recorded it after the person's place changes.
        let reads = |feature| held.over(feature, person) || there(feature);
        let settles = Feature::ExitSettlementManage;
        case.withhold(Shown {
            part: ExitPart::decide(own, reads),
            // The only holder settles their own exit and has to see what they file.
            amounts: reads(settles) && (!own || alone(settles)),
        });
    }
    Ok(cases)
}

/// [`shown`] for the one case a command answers with.
/// # Errors
/// As [`shown`].
pub(super) async fn shown_one(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    case: EmployeeExitCaseResponse,
) -> Result<EmployeeExitCaseResponse, HrError> {
    let one = shown(tx, principal, vec![case]).await?.pop();
    one.ok_or_else(|| HrError::internal("the exit case was not answered"))
}

/// The same for the exits among `events` of a history or a personnel order.
pub(crate) async fn withhold_from_events(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    events: &mut [EmployeeLifecycleEventResponse],
) -> Result<(), HrError> {
    let mut exits: Vec<_> = events
        .iter_mut()
        .filter(|event| EXIT_EVENTS.contains(&event.event_type.as_str()))
        .collect();
    let mut people: Vec<Uuid> = exits.iter().map(|event| event.employee_id).collect();
    people.sort_unstable();
    people.dedup();
    let held = Held::load(tx, principal, &people).await?;
    for event in &mut exits {
        let person = event.employee_id;
        let holds = |feature| held.over(feature, person);
        event.withhold_exit(ExitPart::decide(held.own.is_own(person), holds));
    }
    Ok(())
}

impl EmployeeExitCaseResponse {
    /// Clears what the reader holds no right for.
    fn withhold(&mut self, to: Shown) {
        if !to.part.words {
            self.site_manager_note.clear();
            self.closed_reason = None;
            if let Some(package) = self.settlement_package.as_mut() {
                package.withhold_documents();
            }
        }
        if !to.part.reason {
            self.reason_missing = self.exit_reason_code.is_none();
            self.exit_reason_code = None;
            self.involuntary = false;
            self.notice_required = false;
            for name in [
                &mut self.reported_by_name,
                &mut self.hr_confirmed_by_name,
                &mut self.hq_confirmed_by_name,
                &mut self.approval_submitted_by_name,
                &mut self.closed_by_name,
            ] {
                *name = None;
            }
            self.reason_withheld = true;
        }
        if !to.part.notice {
            self.protected_periods.clear();
            self.dismissal_notice = None;
            self.notice_disposition = None;
            self.notice_pay = None;
        }
        if to.amounts {
            return;
        }
        if let Some(pay) = self.notice_pay.as_mut() {
            pay.amount_won = None;
            pay.unavailable_reason = Some("figures_withheld");
        }
        if let Some(package) = self.settlement_package.as_mut() {
            package.withhold_figures();
        }
    }
}

impl EmployeeLifecycleEventResponse {
    fn withhold_exit(&mut self, part: ExitPart) {
        if !part.words {
            self.comment.clear();
        }
        if !part.reason {
            self.comment_code = None;
            self.reason_code = None;
            // Only a dismissal is refused on its date, so the refusal tells the reason too.
            self.failure_code = None;
            self.failure_reason = None;
            self.reason_withheld = true;
        }
    }
}
