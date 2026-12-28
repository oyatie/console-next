// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who may take which step of an exit. Settling writes the amounts, so it asks for what reads them: a
//! right from a workplace upwards. Whoever handles the exits of a department reports and confirms them.
use console_hr_domain::exits::next_actions::ExitCaseNextAction;
use console_platform_authz::{Feature, Principal};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::HrError;
use crate::authz::{
    HrReach, Tier, authorize_hr_case, holds_scoped, hr_reach_in, out_of_scope, people_in_reach,
};

/// Of `people`, those no scope of `feature` reaches from a workplace upwards. A branch role has no scope
/// below one.
/// # Errors
/// The people's places could not be read.
pub async fn below_workplace(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    feature: Feature,
    people: &[Uuid],
) -> Result<Vec<Uuid>, HrError> {
    if !holds_scoped(principal, feature) {
        return Ok(Vec::new());
    }
    let mut reach = hr_reach_in(principal, feature, Tier::Branch)?;
    if let HrReach::Within { scope, .. } = &mut reach {
        scope.units.clear();
    }
    let above = people_in_reach(tx, &reach, people).await?;
    Ok(people
        .iter()
        .copied()
        .filter(|id| !above.contains(id))
        .collect())
}

/// Refuses to write amounts with a `feature` held over nothing larger than a department.
pub(super) async fn refuse_below_workplace(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    feature: Feature,
    employee: Uuid,
) -> Result<(), HrError> {
    if below_workplace(tx, principal, feature, &[employee])
        .await?
        .is_empty()
    {
        Ok(())
    } else {
        Err(out_of_scope(principal, feature))
    }
}

/// The settlement steps of one case.
pub(super) async fn authorize_settlement(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    branch_id: Option<Uuid>,
    employee: Uuid,
) -> Result<(), HrError> {
    let settles = Feature::ExitSettlementManage;
    authorize_hr_case(tx, principal, settles, branch_id, employee).await?;
    refuse_below_workplace(tx, principal, settles, employee).await
}

/// The rights of which one opens the step, and the one whose only holder may take it on their own record.
fn asks(step: &str) -> (&'static [Feature], Feature) {
    use Feature::{
        EmployeeDirectoryManage, ExitCaseHqConfirm, ExitCaseHrConfirm, ExitCaseReport,
        ExitSettlementManage,
    };
    match step {
        "confirm_exit" => (&[ExitCaseHrConfirm], EmployeeDirectoryManage),
        "confirm_exit_hq" => (&[ExitCaseHqConfirm], ExitCaseHqConfirm),
        "prepare_settlement" => (&[ExitSettlementManage], ExitSettlementManage),
        "cancel_exit" => (&[ExitCaseHrConfirm, ExitCaseReport], ExitCaseHrConfirm),
        _ => (&[ExitCaseHrConfirm, ExitCaseHqConfirm], ExitCaseHrConfirm),
    }
}

/// Says on each step whether this reader may take it: `holds` for the person, and on their own record
/// `only_holder`.
pub(super) fn offer(
    steps: &mut [ExitCaseNextAction],
    own: bool,
    holds: impl Fn(Feature) -> bool,
    only_holder: impl Fn(Feature) -> bool,
) {
    for step in steps {
        let (rights, alone) = asks(&step.key);
        let held = rights.iter().any(|right| holds(*right));
        step.may = Some(held && (!own || only_holder(alone)));
    }
}
