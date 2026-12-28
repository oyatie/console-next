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

use super::types::EmployeeExitCaseResponse;
use crate::HrError;
use crate::authz::{
    HrCaseFacts, HrReach, Tier, authorize_hr_scoped_write, hr_reach_in, people_in_reach,
};
use crate::lifecycle::types::EmployeeLifecycleEventResponse;

/// What a reader is shown of one person's exit.
#[derive(Clone, Copy, Default)]
pub(crate) struct Shown {
    pub part: ExitPart,
    /// What the settlement pays.
    pub amounts: bool,
}

/// By person, in one question for a whole page.
pub(crate) async fn shown_of(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    people: &[Uuid],
) -> Result<HashMap<Uuid, Shown>, HrError> {
    if people.is_empty() {
        return Ok(HashMap::new());
    }
    let own = HrCaseFacts::load(tx, *principal.user_id.as_uuid(), people).await?;
    let (mut held, mut settles) = (HashMap::new(), Vec::new());
    let mut asked: Vec<(HrReach, Vec<Uuid>)> = Vec::new();
    for feature in REASON_READERS {
        let Ok(mut reach) = hr_reach_in(principal, feature, Tier::Branch) else {
            continue;
        };
        // The levels of one line are held at the same places: they are asked about once.
        let at = match asked.iter().position(|(known, _)| *known == reach) {
            Some(at) => at,
            None => {
                asked.push((reach.clone(), people_in_reach(tx, &reach, people).await?));
                asked.len() - 1
            }
        };
        held.insert(feature, asked[at].1.clone());
        if feature == Feature::ExitSettlementManage {
            // Amounts are read from a workplace upwards, never through a department.
            if let HrReach::Within { scope, .. } = &mut reach {
                scope.units.clear();
            }
            settles = people_in_reach(tx, &reach, people).await?;
        }
    }
    let shown = |person: &Uuid| {
        let holds = |feature| {
            held.get(&feature)
                .is_some_and(|people| people.contains(person))
        };
        let part = ExitPart::decide(own.is_own(*person), holds);
        Shown {
            part,
            amounts: part.reason && settles.contains(person),
        }
    };
    Ok(people
        .iter()
        .map(|person| (*person, shown(person)))
        .collect())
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
    let readable = shown_of(tx, principal, &people).await?;
    for case in &mut cases {
        let mut to = readable.get(&case.employee_id).copied().unwrap_or_default();
        // A settlement stays with the place that recorded the exit after the person's place changes.
        let settles = Feature::ExitSettlementManage;
        to.amounts |=
            to.part.reason && authorize_hr_scoped_write(principal, settles, case.branch_id).is_ok();
        case.withhold(to);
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
    let readable = shown_of(tx, principal, &people).await?;
    for event in &mut exits {
        let to = readable.get(&event.employee_id).copied();
        event.withhold_exit(to.unwrap_or_default().part);
    }
    Ok(())
}

impl EmployeeExitCaseResponse {
    /// Clears what the reader holds no right for.
    fn withhold(&mut self, to: Shown) {
        if !to.part.words {
            self.site_manager_note.clear();
            self.closed_reason = None;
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
