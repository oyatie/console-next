// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a person is paid stays closed to whoever keeps the staff records without the payroll right.
//! Each read is made by four accounts that may all edit the record: without a payroll right, with one
//! for another department, with one, and the person themselves. The first two get the record without the
//! amount, and no write of theirs tells them whether they guessed it.
use super::*;
use crate::support::{add_user, app_config, ctx, keys, role_pool, token};
use console_app::{AppState, DatabaseDependency, build_router};

#[path = "pay_closed/contracts.rs"]
mod contracts;
#[path = "pay_closed/kept.rs"]
mod kept;
#[path = "pay_closed/reads.rs"]
mod reads;
#[path = "pay_closed/requests.rs"]
mod requests;
#[path = "pay_closed/writes.rs"]
mod writes;

const WON: i64 = 3_100_000;

struct Paid {
    w: World,
    /// May edit every staff record, and nothing about payroll.
    hr: Ctx,
    /// The same, with payroll for the other department.
    elsewhere: Ctx,
    /// The same, with payroll for everyone.
    payroll: Ctx,
    /// The person, who also keeps staff records.
    own: Ctx,
    contract: String,
}

async fn account(w: &mut World, roles: &[(&Value, &str, Option<&str>)]) -> Ctx {
    let user = add_user(&w.pool, w.org, &[]).await;
    for (role, kind, node) in roles {
        w.grant(user, role, kind, *node).await;
    }
    ctx(&w.pool, w.org, user, &[], None).await
}

/// a1 is paid 3,100,000 a month, corrected once and written in a contract.
async fn paid(pool: PgPool) -> Paid {
    let records = json!([{ "domain": "hr_basic", "levels": ["edit"] }]);
    let mut w = world::world_in_setup(pool, records.clone()).await;
    let a1 = format!("/api/v1/employees/{}", w.a1);
    let (_, card) = w.ops.call("GET", &a1, None).await;
    let correction = json!({
        "changes": { "base_pay": WON, "pay_unit": "MONTHLY" }, "reason_code": "DATA_ENTRY_ERROR",
        "expected_updated_at": card["employee"]["updated_at"],
    });
    w.ok("PATCH", &a1, correction).await;
    let contract = w
        .ok(
            "POST",
            &format!("{a1}/contracts"),
            json!({ "kind": "OPEN_ENDED", "start_date": "2026-01-02", "wage_won": WON,
                    "pay_unit": "MONTHLY", "weekly_minutes": 2400 }),
        )
        .await;
    go_live::go_live(&w.pool, w.org).await;
    let hr = w.role("HR records", records).await;
    let pay = json!([{ "domain": "pay", "levels": ["view", "edit"] }]);
    let pay = w.role("Payroll", pay).await;
    let other = w.dept_y.clone();
    let everyone = (&hr, "TENANT", None);
    let accounts = [
        account(&mut w, &[everyone]).await,
        account(&mut w, &[everyone, (&pay, "DEPARTMENT", Some(&other))]).await,
        account(&mut w, &[everyone, (&pay, "TENANT", None)]).await,
        account(&mut w, &[everyone]).await,
    ];
    let [hr, elsewhere, payroll, own] = accounts;
    sqlx::query("UPDATE users SET employee_id = $2::uuid WHERE id = $1")
        .bind(own.user.as_uuid())
        .bind(&w.a1)
        .execute(&w.pool)
        .await
        .unwrap();
    Paid {
        contract: contract["id"].as_str().unwrap().to_owned(),
        w,
        hr,
        elsewhere,
        payroll,
        own,
    }
}

impl Paid {
    fn a1(&self, below: &str) -> String {
        format!("/api/v1/employees/{}{below}", self.w.a1)
    }

    /// Reads `uri` as each account and gives `at` of the answer to `check` with whether pay is open.
    async fn each(
        &self,
        method: &str,
        uri: &str,
        body: Option<Value>,
        check: impl Fn(&Value, bool),
    ) {
        for (who, reader, open) in [
            ("no payroll right", &self.hr, false),
            ("payroll of another department", &self.elsewhere, false),
            ("payroll", &self.payroll, true),
            ("their own record", &self.own, true),
        ] {
            let (status, out) = reader.call(method, uri, body.clone()).await;
            assert_eq!(status, StatusCode::OK, "{who}: {out}");
            if !open {
                let text = out.to_string();
                assert!(!text.contains("3100000"), "{who}: {text}");
                assert!(!text.contains("3000000"), "{who}: {text}");
            }
            check(&out, open);
        }
    }

    /// The four readers where the change history is released.
    async fn with_history(mut self) -> Self {
        let keys = keys();
        let toggle = ("CONSOLE_RELEASE_TOGGLES", "hr-corrections".to_owned());
        let runtime = role_pool(&self.w.pool, "console_rt", None).await;
        let state = AppState::new(
            app_config(&keys, [toggle]),
            DatabaseDependency::Postgres(runtime),
        );
        let service = build_router(state.unwrap());
        for reader in [
            &mut self.hr,
            &mut self.elsewhere,
            &mut self.payroll,
            &mut self.own,
        ] {
            reader.token = token(&self.w.pool, &keys, reader.org, reader.user, &[]).await;
            reader.service = service.clone();
        }
        self
    }

    async fn updated_at(&self) -> Value {
        let (_, card) = self.hr.call("GET", &self.a1(""), None).await;
        card["employee"]["updated_at"].clone()
    }

    /// The wage and unit now in force, read with the payroll right.
    async fn in_force(&self) -> (Value, Value) {
        let (_, list) = self.payroll.call("GET", &self.a1("/contracts"), None).await;
        let live = (list["items"].as_array().unwrap().iter())
            .find(|row| row["in_force"] == true)
            .unwrap();
        (live["wage_won"].clone(), live["pay_unit"].clone())
    }
}
