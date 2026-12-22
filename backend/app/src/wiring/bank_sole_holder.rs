// SPDX-License-Identifier: LicenseRef-Proprietary
//! A salary account confirmed by its only Bank holder, on the sole-holder mechanism payroll and
//! org change use: the same independent recipients, the passkey bound to the consent, the governed
//! exception and its notices.
use console_governance_domain::exception::{RuleCode, SubjectType};
use console_hr_adapter_postgres::bank_account::{BankSoleHolderPort, SoleHolderFuture};
use console_kernel_core::{OrgId, UserId};
use console_platform_auth::PasskeyService;
use serde_json::Value;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::orgchange_sole_holder::{
    SoleHolderKind, independent_of_in_tx, record_sole_holder_in_tx,
};

const BANK_ACCOUNT: SoleHolderKind = SoleHolderKind {
    rule: RuleCode::BankAccountSoleHolder,
    subject_type: SubjectType::Employee,
    subject_key: "employee_id",
    category: "employee_bank_account.sole_holder",
    object_kind: "employee",
};

/// The composition root's half of HR's sole-holder confirmation.
pub struct PgBankSoleHolderPort;

impl BankSoleHolderPort for PgBankSoleHolderPort {
    fn recipients<'tx>(
        &self,
        tx: &'tx mut Transaction<'_, Postgres>,
        org: OrgId,
        actor: UserId,
        readers: Vec<Uuid>,
    ) -> SoleHolderFuture<'tx, Vec<Uuid>> {
        Box::pin(independent_of_in_tx(tx, org, actor, readers))
    }

    fn record<'tx>(
        &self,
        tx: &'tx mut Transaction<'_, Postgres>,
        passkeys: PasskeyService,
        actor: UserId,
        consent: Value,
        step_up: Value,
    ) -> SoleHolderFuture<'tx, Uuid> {
        Box::pin(record_sole_holder_in_tx(
            tx,
            passkeys,
            actor,
            consent,
            step_up,
            BANK_ACCOUNT,
        ))
    }
}
