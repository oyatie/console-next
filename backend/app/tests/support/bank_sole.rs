// SPDX-License-Identifier: LicenseRef-Proprietary
//! One Bank edit holder who entered an unconfirmed salary account for an employee with no login,
//! and the requests the web sends about it.
#![allow(dead_code)]
use super::entered::{entered, input, keyring, principal, seen, vault};
use super::harness::Harness;
use super::{fixtures, http, pay_view, people, step_up};
use ::http::StatusCode;
use console_kernel_core::UserId;
use console_platform_auth::{MobilePasskeyStepUpBinding, MobileStepUpActionKind};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

pub struct World {
    pub h: Harness,
    /// The only Bank edit holder, who entered the account.
    pub hr: UserId,
    pub person: Uuid,
    pub employee: Uuid,
    pub keys: step_up::Keys,
}

pub async fn world(pool: PgPool) -> World {
    let h = Harness::new(pool, "bank-sole").await;
    let (_, hr, employee) = entered(&h, vault(keyring("k1", &[("k1", 0x51)]))).await;
    let (_, person) = people::bind_user_to_distinct_person(&h.pool, hr).await;
    World {
        h,
        hr,
        person,
        employee,
        keys: step_up::Keys::new(),
    }
}

/// The same, entered by the tenant's bootstrap administrator as onboarding creates it: its ops
/// account, a super admin bound to a person of its own, holding no Bank grant of its own.
pub async fn admin_world(pool: PgPool) -> World {
    let h = Harness::new(pool, "bank-sole-admin").await;
    let admin = h.user("bank-admin").await;
    // rls-arming: ok the owner shapes the account as tenant onboarding does.
    sqlx::query(
        "UPDATE users SET is_tenant_ops = true, roles = ARRAY['SUPER_ADMIN'] WHERE id = $1",
    )
    .bind(admin.as_uuid())
    .execute(&h.pool)
    .await
    .unwrap();
    let (_, person) = people::bind_user_to_distinct_person(&h.pool, admin).await;
    let (_, employee) = h.run_with_line("APPROVED", admin).await;
    let rt = console_platform_test_support::runtime_role_pool(&h.pool).await;
    let hr = console_hr_adapter_postgres::HrService::new(rt)
        .with_rrn_vault(Some(vault(keyring("k1", &[("k1", 0x51)]))));
    let proof = step_up::Keys::new()
        .write(&h.pool, h.org, admin, employee, step_up::ENTRY)
        .await;
    let passkeys = console_platform_test_support::soft_passkey::passkey_service();
    hr.record_bank_account(
        principal(h.org, admin),
        employee,
        input(proof, json!(null)),
        Some(&passkeys),
    )
    .await
    .unwrap();
    World {
        h,
        hr: admin,
        person,
        employee,
        keys: step_up::Keys::new(),
    }
}

impl World {
    /// The served router as `user`, with passkeys.
    pub async fn web(&self, user: UserId) -> http::Ctx {
        self.web_as(user, &["EXECUTIVE"]).await
    }

    /// The served router as `user` holding `roles`, with passkeys.
    pub async fn web_as(&self, user: UserId, roles: &[&str]) -> http::Ctx {
        http::ctx(&self.h.pool, *self.h.org.as_uuid(), user, roles, None).await
    }

    /// The served router as `user`, with the approval inbox released.
    pub async fn inbox(&self, user: UserId) -> http::Ctx {
        fixtures::ctx(
            &self.h.pool,
            *self.h.org.as_uuid(),
            user,
            &["EXECUTIVE"],
            None,
        )
        .await
    }

    pub fn path(&self) -> String {
        format!("/api/v1/employees/{}/bank-account", self.employee)
    }

    /// The offer the status carries for `ctx`'s reader; null when there is none.
    pub async fn offer(&self, ctx: &http::Ctx) -> Value {
        let (status, body) = ctx.call("GET", &self.path(), None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body.get("sole_holder").cloned().unwrap_or(Value::Null)
    }

    /// Another account with the Bank grant at `levels`: of a person of its own, or of `person`.
    pub async fn holder(&self, name: &str, levels: &[&str], person: Option<Uuid>) -> UserId {
        let user = self.h.user(name).await;
        pay_view::grant_bank_levels(&self.h.pool, self.h.org, user, levels).await;
        match person {
            Some(person) => {
                people::bind_user_to_person(&self.h.pool, user, person).await;
            }
            None => {
                people::bind_user_to_distinct_person(&self.h.pool, user).await;
            }
        }
        user
    }

    /// A confirmation alone, its passkey bound to `hash`, as the web sends it.
    pub async fn confirm_alone(
        &mut self,
        ctx: &http::Ctx,
        hash: &Value,
        acknowledged: bool,
    ) -> (StatusCode, Value) {
        let binding = MobilePasskeyStepUpBinding::bound(
            MobileStepUpActionKind::ExceptionDecide,
            self.employee,
            hash.as_str().unwrap().to_owned(),
        );
        let proof = self
            .keys
            .assert_json(&self.h.pool, self.h.org, ctx.user, binding)
            .await;
        let body = json!({
            "expected_recorded_at": seen(&self.h, self.employee).await,
            "sole_holder_acknowledged": acknowledged,
            "sole_holder_step_up": proof,
        });
        let path = format!("{}/confirm", self.path());
        ctx.call("POST", &path, Some(body)).await
    }

    /// The bank sole-holder exceptions recorded, and whether the account is confirmed.
    // rls-arming: ok the owner reads what the requests wrote.
    pub async fn written(&self) -> (i64, bool) {
        let exceptions: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM governed_exceptions WHERE org_id = $1 AND rule_code = 'BANK_ACCOUNT_SOLE_HOLDER'",
        )
        .bind(self.h.org.as_uuid())
        .fetch_one(&self.h.pool)
        .await
        .unwrap();
        let confirmed: bool = sqlx::query_scalar(
            "SELECT confirmed_at IS NOT NULL FROM employee_bank_accounts WHERE employee_id = $1",
        )
        .bind(self.employee)
        .fetch_one(&self.h.pool)
        .await
        .unwrap();
        (exceptions, confirmed)
    }

    /// `user`'s passkey step-up over the review of `object`, as the web signs it.
    pub async fn review_proof(&mut self, user: UserId, object: Uuid) -> Value {
        let hash = hex::encode(Sha256::digest(br#"{"acknowledged":true}"#));
        let binding = MobilePasskeyStepUpBinding::bound(
            MobileStepUpActionKind::ExceptionDecide,
            object,
            hash,
        );
        self.keys
            .assert_json(&self.h.pool, self.h.org, user, binding)
            .await
    }

    /// The reviews recorded of the confirmation on `exception`.
    // rls-arming: ok the owner reads what the requests wrote.
    pub async fn reviewed(&self, exception: Uuid) -> i64 {
        sqlx::query_scalar(
            "SELECT count(*) FROM audit_events WHERE org_id = $1 AND action = 'exception.review' \
               AND target_type = 'governed_exception' AND target_id = $2",
        )
        .bind(self.h.org.as_uuid())
        .bind(exception.to_string())
        .fetch_one(&self.h.pool)
        .await
        .unwrap()
    }

    /// The bank confirmations waiting in `ctx`'s reader's inbox, as their links.
    pub async fn reviews(&self, ctx: &http::Ctx) -> Vec<Value> {
        let (status, inbox) = ctx.call("GET", "/api/v1/me/action-inbox", None).await;
        assert_eq!(status, StatusCode::OK, "{inbox}");
        inbox["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["kind"] == "bank_account_sole_holder_review")
            .map(|item| item["links"].clone())
            .collect()
    }
}

/// The review of the confirmation recorded on `exception`, carrying `step_up` when given.
pub async fn review(
    ctx: &http::Ctx,
    exception: Uuid,
    step_up: Option<Value>,
) -> (StatusCode, Value) {
    let path = format!("/api/v1/approvals/bank_account_confirm:{exception}/sole-holder-review");
    let body = step_up.map_or_else(|| json!({}), |step_up| json!({ "step_up": step_up }));
    ctx.call("POST", &path, Some(body)).await
}

pub fn code(body: &Value) -> &str {
    body["error"]["code"]
        .as_str()
        .or_else(|| body["code"].as_str())
        .unwrap_or_default()
}
