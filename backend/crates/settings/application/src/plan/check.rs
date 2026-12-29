// SPDX-License-Identifier: LicenseRef-Proprietary
//! When a change starts, and whether it is a loosening then.
use super::ChangeError;
use crate::{ChangeSetting, ScopedRows, StoreFacts};
use console_kernel_core::Timestamp;
use console_settings_domain::{
    AcceptedChange, Direction, OverrideRow, SettingError, SettingKey, SettingValue,
    check_scoped_change, direction, resolve_chain,
};
use time::{OffsetDateTime, Time, macros::offset};

pub(super) type Checked = (AcceptedChange, Vec<OverrideRow>);

/// The moment a change starts, and the change checked for it. No date, or the day on which it first
/// may start, means as early as it may: people pick a day, and that day has begun.
pub(super) fn start(
    asked: Option<Timestamp>,
    now: Timestamp,
    check: impl Fn(Timestamp) -> Result<Checked, SettingError>,
) -> Result<(Timestamp, Checked), ChangeError> {
    let at = asked.unwrap_or(now);
    let error = match check(at) {
        Ok(checked) => return Ok((at, checked)),
        Err(error) => error,
    };
    let earliest = match error {
        SettingError::LooseningTooSoon { earliest, .. } => earliest,
        SettingError::Backdated(_) => match check(now) {
            Err(SettingError::LooseningTooSoon { earliest, .. }) => earliest,
            _ => now,
        },
        _ => return Err(error.into()),
    };
    if asked.is_none_or(|day| begins_the_day_of(day, earliest)) {
        return Ok((earliest, check(earliest)?));
    }
    Err(match error {
        SettingError::Backdated(_) => ChangeError::TooSoon {
            error: error.into(),
            earliest,
        },
        other => other.into(),
    })
}

fn begins_the_day_of(at: Timestamp, moment: Timestamp) -> bool {
    let korea = |t: OffsetDateTime| t.to_offset(offset!(+9));
    korea(at).time() == Time::MIDNIGHT && korea(at).date() == korea(moment).date()
}

/// A change is a loosening when it is looser than the value in force now or than the one that will
/// be in force at `at`. One that loosens nothing takes back every looser value planned for its place.
pub(super) fn check_at(
    key: SettingKey,
    cmd: &ChangeSetting,
    facts: &StoreFacts,
    scope: &ScopedRows,
    in_force: Option<SettingValue>,
    at: Timestamp,
) -> Result<Checked, SettingError> {
    let check = |value| {
        let layer = scope.layer;
        check_scoped_change(
            key,
            &cmd.value,
            at,
            facts.now,
            value,
            facts.onboarding,
            layer,
        )
    };
    let mut accepted = check(in_force)?;
    let (ended, kept): (Vec<_>, Vec<_>) = scope.rows.iter().copied().partition(|row| {
        row.scope_entity_id == cmd.scope_entity_id
            && row.effective_from > facts.now
            && direction(key, Some(row.value), accepted.value) == Direction::Tighten
    });
    let then = match resolve_chain(key, &kept, &scope.chain, at) {
        Ok(resolved) => Some(resolved.value),
        Err(SettingError::FactUndeclared(_)) => None,
        Err(other) => return Err(other),
    };
    let later = check(then)?.direction;
    if [accepted.direction, later].contains(&Direction::Loosen) {
        accepted.direction = Direction::Loosen;
        return Ok((accepted, Vec::new()));
    }
    if later == Direction::Tighten || !ended.is_empty() {
        accepted.direction = Direction::Tighten;
    }
    Ok((accepted, ended))
}
