// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, dead_code)]
//! A fresh passkey assertion bound to a person's salary account, as the web client sends it with
//! every account write.

use console_hr_adapter_postgres::bank_account::write_binding;
use console_kernel_core::{OrgId, UserId};
use console_platform_auth::{MobilePasskeyStepUpBinding, MobilePasskeyStepUpEnvelope};
use console_platform_test_support::soft_passkey::{SoftKey, passkey_service};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

/// What a passkey for the fixtures' usual entry proves: bank 088, a number ending 6789.
pub const ENTRY: &str = "RECORD:088:6789";

/// One passkey per account, enrolled once.
pub struct Keys(Vec<(UserId, SoftKey)>);

impl Keys {
    pub fn new() -> Self {
        Self(Vec::new())
    }

    async fn key(&mut self, pool: &PgPool, org: OrgId, user: UserId) -> &mut SoftKey {
        if !self.0.iter().any(|(u, _)| *u == user) {
            self.0.push((user, SoftKey::enroll(pool, org, user).await));
        }
        &mut self.0.iter_mut().find(|(u, _)| *u == user).unwrap().1
    }

    /// An assertion bound to `binding`, signed by `user`'s passkey, as a request body carries it.
    pub async fn assert_json(
        &mut self,
        pool: &PgPool,
        org: OrgId,
        user: UserId,
        binding: MobilePasskeyStepUpBinding,
    ) -> Value {
        let start = passkey_service()
            .start_mobile_step_up(pool, *user.as_uuid(), binding.clone())
            .await
            .unwrap();
        let key = self.key(pool, org, user).await;
        let mut challenge = serde_json::to_value(start.challenge).unwrap();
        challenge["publicKey"]["allowCredentials"] =
            json!([{ "type": "public-key", "id": key.credential_id() }]);
        json!({
            "binding": binding,
            "assertion": { "ceremony_id": start.ceremony_id, "credential": key.assert(&challenge).unwrap() },
        })
    }

    /// The same, as the envelope a direct service call takes.
    pub async fn assert(
        &mut self,
        pool: &PgPool,
        org: OrgId,
        user: UserId,
        binding: MobilePasskeyStepUpBinding,
    ) -> MobilePasskeyStepUpEnvelope {
        serde_json::from_value(self.assert_json(pool, org, user, binding).await).unwrap()
    }

    /// An assertion for `operation` on `employee`'s salary account, as JSON for a request body.
    pub async fn write(
        &mut self,
        pool: &PgPool,
        org: OrgId,
        user: UserId,
        employee: Uuid,
        operation: &str,
    ) -> Value {
        self.assert_json(pool, org, user, write_binding(employee, operation))
            .await
    }
}
