// SPDX-License-Identifier: LicenseRef-Proprietary
//! The VAT unit a certificate's planned change gives the company: it is taken back with that change, never alone.

use console_entity_application::Actor;
use console_entity_domain::SystemReason;
use uuid::Uuid;

use super::{REASON, Written, from, refused, tables, take_back};
use crate::history::Record;
use crate::{Admitted, PgEntityError, Tx};

const DERIVED: &str = SystemReason::VatUnitDerived.as_str();

/// What the company itself planned for a day, with the copies written over it.
pub(super) fn companys_own(day: &[Written]) -> Result<Vec<Uuid>, PgEntityError> {
    let own = |w: &&Written| w.reason_code != DERIVED && w.reason_code != REASON;
    let first = day.iter().filter(own).map(|w| w.version).min();
    let given = day.iter().filter(|w| w.reason_code == DERIVED);
    if first.is_none() || given.map(|w| w.version).max() > first {
        return Err(refused("planned_change_certificate"));
    }
    let own = day.iter().filter(|w| Some(w.version) >= first);
    Ok(own.map(|w| w.id).collect())
}

/// Take back the VAT unit the company has from `day` because of a certificate's change written at one of the times `at`.
pub(super) async fn take_back_unit(
    tx: &mut Tx<'_>,
    actor: &Actor,
    admitted: Admitted,
    entity: Uuid,
    (day, at): (time::Date, &[time::OffsetDateTime]),
) -> Result<(), PgEntityError> {
    crate::workplace::lock_entity(tx, entity).await?;
    let written = from(tx, Record::Entity, entity, day).await?;
    let given = |w: &Written| {
        w.effective_from == day && w.reason_code == DERIVED && at.contains(&w.created_at)
    };
    let Some(first) = written.iter().filter(|w| given(w)).map(|w| w.version).min() else {
        return Ok(());
    };
    let mut later = written.iter().filter(|w| w.version >= first);
    // A copy stands for what it was written over; anything else was built on this unit.
    if later.any(|w| !given(w) && w.reason_code != REASON) {
        return Err(refused("planned_change_followed"));
    }
    let ids = written.iter().filter(|w| w.version >= first);
    let ids: Vec<Uuid> = ids.map(|w| w.id).collect();
    let company = tables(Record::Entity);
    take_back(tx, actor, admitted, (&company, entity), &ids).await?;
    Ok(())
}
