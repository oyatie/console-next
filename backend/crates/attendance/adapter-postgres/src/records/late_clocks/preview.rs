// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a save leaves out of a day whose clock events are on screen, shown before it is pressed.

use std::collections::HashMap;

use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::one_day::DayPay;
use super::{closed, left_outside};
use crate::records::cells::Judged;
use crate::records::clocks::stored_clocks;
use crate::records::roster::Member;
use crate::records::thresholds::RecordSettings;
use crate::schedule::ScheduleStoreError;
use crate::schedule::universe::Universe;

/// Puts it on each previewed day that names the clock event it was decided on.
pub(in crate::records) async fn show_left_out(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    u: &Universe,
    members: &HashMap<Uuid, Member>,
    settings: &RecordSettings,
    judged: &mut [Judged],
) -> Result<(), ScheduleStoreError> {
    let seen = || {
        judged
            .iter()
            .map(|j| &j.cell)
            .filter(|c| c.clocked_at.is_some())
    };
    let dates = || seen().map(|c| c.work_date);
    let (Some(first), Some(last)) = (dates().min(), dates().max()) else {
        return Ok(());
    };
    let people: Vec<Uuid> = seen().map(|c| c.employee_id).collect();
    let clocks = stored_clocks(tx, &people, first, last).await?;
    let stored = clocks.iter().flat_map(|(person, days)| {
        let days = days.iter();
        days.map(|(day, stored)| (*person, *day, stored.stored_at))
    });
    let closed = closed(tx, org, stored.collect()).await?;
    for j in judged.iter_mut().filter(|j| j.cell.clocked_at.is_some()) {
        let (person, date) = (j.cell.employee_id, j.cell.work_date);
        let stored = clocks.get(&person).and_then(|days| days.get(&date));
        let placed = members.get(&person).and_then(|m| m.on(date));
        if let (Some(after), Some(stored), Some(placed)) = (&mut j.preview.after, stored, placed) {
            let (_, plan) = u.day(&placed, &u.layers_for(&placed), date);
            let entity = placed.legal_entity_id;
            let current = settings.for_entity(entity)?;
            let close = closed.get(&(person, date));
            let then = close
                .map(|close| settings.at(entity, close.at))
                .transpose()?;
            let notice = then.unwrap_or(current).notice_minutes;
            let entry = after.entry.as_ref();
            let left = left_outside(date, stored, entry, &plan, current.long_span_minutes);
            after.clock_difference = left.map(|left| left.past(notice, DayPay::default()));
        }
    }
    Ok(())
}
