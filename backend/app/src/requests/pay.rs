// SPDX-License-Identifier: LicenseRef-Proprietary
//! A kept answer names a pay only under the staff record's own current rule.
use console_hr_adapter_postgres::HrService;
use console_platform_authz::Principal;
use console_platform_request_context::record_access::outcome::ReadFuture;
use console_platform_request_context::record_access::pay::PayReader;
use sqlx::PgPool;
use uuid::Uuid;

pub(crate) const PAY_READER: PayReader = PayReader(may_read);

fn may_read<'a>(pool: &'a PgPool, p: &'a Principal, people: Vec<Uuid>) -> ReadFuture<'a> {
    Box::pin(async move {
        (HrService::new(pool.clone())
            .may_read_pay_of(p.clone(), people)
            .await)
            .unwrap_or(false)
    })
}
