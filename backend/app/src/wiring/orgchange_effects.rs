// SPDX-License-Identifier: LicenseRef-Proprietary
//! What follows from where people are placed, for the org-change check: each owner resolves its
//! own records in the change's transaction.

use console_entity_adapter_postgres::insured_at_in_tx;
use console_kernel_core::KernelError;
use console_orgchange_adapter_postgres::{
    PlacedFact, PlacedFacts, PlacedFactsFuture, PlacedFactsPort,
};
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

pub(crate) struct PgPlacedFactsPort;

impl PlacedFactsPort for PgPlacedFactsPort {
    fn placed_facts<'tx>(
        &self,
        tx: &'tx mut Transaction<'_, Postgres>,
        people: Vec<Uuid>,
        on: Date,
    ) -> PlacedFactsFuture<'tx> {
        Box::pin(async move {
            let mut facts = PlacedFacts::new();
            #[cfg(feature = "attendance")]
            for (person, pattern) in
                console_attendance_adapter_postgres::schedule::deciding_patterns_in_tx(
                    tx, &people, on,
                )
                .await
                .map_err(unavailable)?
            {
                let key = ("WORK_SCHEDULE", String::new());
                let fact = PlacedFact::Recorded(pattern);
                facts.entry(person).or_default().insert(key, fact);
            }
            for cover in insured_at_in_tx(tx, &people, on)
                .await
                .map_err(unavailable)?
            {
                let fact = cover
                    .insured_workplace_id
                    .map_or(PlacedFact::Unrecorded(cover.workplace_id), |at| {
                        PlacedFact::Recorded(Some(at))
                    });
                facts
                    .entry(cover.employee_id)
                    .or_default()
                    .insert(("INSURANCE_WORKPLACE", cover.insurer), fact);
            }
            Ok(facts)
        })
    }
}

fn unavailable(error: impl std::fmt::Display) -> KernelError {
    KernelError::internal(format!("what a placement decides is unavailable: {error}"))
}
