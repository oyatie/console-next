// SPDX-License-Identifier: LicenseRef-Proprietary
//! Payroll's answer to whose next regular payroll is which. Payroll owns its calendar, its groups
//! and who may see them, and this adapter may not reach it: the composition root wires the two.
use std::future::Future;
use std::pin::Pin;

use console_kernel_core::{KernelError, OrgId, UserId};
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct NextPayday {
    pub employee_id: Uuid,
    pub pay_group: String,
    /// The month the pay is for.
    pub month: Date,
    pub cutoff_on: Option<Date>,
    pub pay_on: Date,
    /// That payroll needs no wage recorded: one is, or its amounts are approved.
    pub has_wage: bool,
}

/// The future a [`NextPaydayPort`] call returns; it borrows the caller's transaction.
pub type NextPaydayFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Vec<NextPayday>, KernelError>> + Send + 'a>>;

pub trait NextPaydayPort: Send + Sync {
    /// Everyone on a payroll `reader` may see, with those still waiting for a detail of theirs on `today`,
    /// soonest first: approved ones to be paid, then the first that can still change.
    fn next_paydays<'tx>(
        &self,
        tx: &'tx mut Transaction<'_, Postgres>,
        org: OrgId,
        reader: UserId,
        today: Date,
    ) -> NextPaydayFuture<'tx>;
}
