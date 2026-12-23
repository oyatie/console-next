// SPDX-License-Identifier: LicenseRef-Proprietary
//! Payroll's next paydays for the data check, on the payroll adapter's own calendar and visibility.
use console_hr_adapter_postgres::directory::data_health::{
    NextPayday, NextPaydayFuture, NextPaydayPort,
};
use console_kernel_core::{OrgId, UserId};
use console_payroll_adapter_postgres::pay_groups::next_paydays_in_tx;
use sqlx::{Postgres, Transaction};
use time::Date;

pub(crate) struct PgNextPaydayPort;

impl NextPaydayPort for PgNextPaydayPort {
    fn next_paydays<'tx>(
        &self,
        tx: &'tx mut Transaction<'_, Postgres>,
        org: OrgId,
        reader: UserId,
        today: Date,
    ) -> NextPaydayFuture<'tx> {
        Box::pin(async move {
            Ok(next_paydays_in_tx(tx, org, reader, today)
                .await?
                .into_iter()
                .map(|next| NextPayday {
                    employee_id: next.employee_id,
                    pay_group: next.pay_group,
                    month: next.month,
                    cutoff_on: next.cutoff_on,
                    pay_on: next.pay_on,
                    has_wage: next.has_wage,
                })
                .collect())
        })
    }
}
