// SPDX-License-Identifier: LicenseRef-Proprietary
//! What becomes of the access given on a closing department is chosen with the change and
//! happens when the department closes, not before: a change that never applies takes nothing.
use console_app::org_change_schedule::apply_due_org_changes;
use console_kernel_core::{OrgId, UserId};
use console_platform_test_support::soft_passkey::SoftKey;
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use time::Duration;
use uuid::Uuid;

use super::fixture::{CHANGES, Tenant, code, day, seed, tenant, today};
use super::harness::{Caller, released, token, user};
use super::late::{approver, decided, routed};
use super::org_change_fixtures::grant_levels;
use super::redate::redate;

/// The approval document of a change, as `reader` sees it.
async fn document(t: &Tenant, reader: &Caller, id: &str) -> Value {
    let reader = Caller {
        service: released(&t.owner, &t.keys, "approvals").await,
        token: reader.token.clone(),
    };
    let path = format!("/api/v1/approvals/org_change:{id}");
    reader.send("GET", &path, None, false).await.1
}

/// Somebody who proves each choice with a passkey.
pub struct Manager {
    pub caller: Caller,
    key: SoftKey,
}

impl Manager {
    pub async fn new(t: &Tenant, id: UserId, role: &str) -> Self {
        Self {
            caller: Caller {
                service: t.ops.service.clone(),
                token: Some(token(&t.owner, &t.keys, t.org, id, role).await),
            },
            key: SoftKey::enroll(&t.owner, OrgId::from_uuid(t.org), id).await,
        }
    }

    /// The drafter, who manages access for the whole company.
    pub async fn drafter(t: &Tenant) -> Self {
        let sql = format!(
            "UPDATE users SET is_tenant_ops = true, principal_kind = 'OPERATIONS' WHERE id = '{}'",
            t.actor
        );
        seed(&t.owner, t.org, sql).await;
        Self::new(t, UserId::from_uuid(t.actor), "SUPER_ADMIN").await
    }

    /// Somebody who manages access on one place only.
    pub async fn on(t: &Tenant, place: (&str, &str, Uuid)) -> Self {
        let id = user(&t.owner, t.org, "MEMBER").await;
        for domain in ["access", "hr_basic"] {
            grant_levels(&t.owner, id, domain, &["view", "edit"]).await;
        }
        scope(t, *id.as_uuid(), place).await;
        Self::new(t, id, "MEMBER").await
    }

    /// Moves the access `grant` to `to`, or ends it.
    pub async fn choose(
        &mut self,
        t: &Tenant,
        id: &str,
        grant: Uuid,
        to: Option<(&str, Uuid)>,
    ) -> (StatusCode, Value) {
        let to = to.map(|(kind, node)| json!({"kind": kind, "nodeId": node}));
        let body = json!({
            "moves": [{"grantId": grant, "to": to}],
            "step_up": self.key.step_up(&t.owner).await,
        });
        let path = format!("{CHANGES}/{id}/access-moves");
        self.caller.send("PUT", &path, Some(body), false).await
    }

    pub async fn moves(&self, id: &str) -> (StatusCode, Value) {
        let path = format!("{CHANGES}/{id}/access-moves");
        self.caller.send("GET", &path, None, false).await
    }

    /// The changes whose access waits for them.
    pub async fn waiting(&self) -> Vec<String> {
        let inbox = "/api/v1/me/action-inbox?filter=turn";
        let (status, page) = self.caller.send("GET", inbox, None, false).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        let ids = page["items"].as_array().unwrap().iter();
        let ids = ids.filter(|i| i["kind"] == "access_move");
        ids.map(|i| i["links"][0]["id"].as_str().unwrap().to_owned())
            .collect()
    }
}

/// Puts every company-wide grant of `account` on one place.
pub async fn scope(t: &Tenant, account: Uuid, (kind, column, node): (&str, &str, Uuid)) {
    let sql = format!(
        "UPDATE access_grants SET scope_kind = '{kind}', {column} = '{node}' \
          WHERE account_id = '{account}' AND scope_kind = 'TENANT'"
    );
    seed(&t.owner, t.org, sql).await;
}

/// A department with one person's access on it: `(department, account, grant)`.
pub async fn held(t: &Tenant, parent: Uuid) -> (Uuid, Uuid, Uuid) {
    let team = t.dept("Team", parent).await;
    let (account, grant) = holds(t, team, ("hr_basic", &["view"])).await;
    (team, account, grant)
}

/// Somebody with access on `unit`: `(account, grant)`.
pub async fn holds(t: &Tenant, unit: Uuid, (domain, levels): (&str, &[&str])) -> (Uuid, Uuid) {
    let account = user(&t.owner, t.org, "MEMBER").await;
    grant_levels(&t.owner, account, domain, levels).await;
    let account = *account.as_uuid();
    scope(t, account, ("DEPARTMENT", "org_unit_id", unit)).await;
    let grant = sqlx::query_scalar("SELECT id FROM access_grants WHERE account_id = $1");
    let grant = grant.bind(account).fetch_one(&t.owner).await.unwrap();
    (account, grant)
}

/// The places where `account` has live access.
pub async fn places(t: &Tenant, account: Uuid) -> Vec<Uuid> {
    sqlx::query_scalar(
        "SELECT COALESCE(org_unit_id, workplace_id, legal_entity_id, org_id) FROM access_grants \
          WHERE account_id = $1 AND status = 'ACTIVE' ORDER BY granted_at",
    )
    .bind(account)
    .fetch_all(&t.owner)
    .await
    .unwrap()
}

/// Drafts the closing of `team` on `on`.
pub async fn closing(t: &Tenant, team: Uuid, on: &str) -> String {
    let ops = json!([{"op": "DISSOLVE_ORG_UNIT", "orgUnitId": team}]);
    t.draft("DISSOLVE", team, ops, on).await
}

/// Submits `id`, confirming that access nobody decided on ends.
pub async fn submit(t: &Tenant, id: &str) -> (StatusCode, Value) {
    let path = format!("{CHANGES}/{id}/preflight");
    let (status, checked) = t.ops.send("POST", &path, Some(json!({})), false).await;
    assert_eq!(status, StatusCode::OK, "{checked}");
    let report = &checked["preflight"];
    let warned = report["warnings"].as_array().unwrap().iter();
    let warned: Vec<&Value> = warned
        .filter(|w| w["acknowledge"] == json!(true))
        .map(|w| &w["code"])
        .collect();
    let body = json!({"receipt": report["receipt"], "acknowledged": warned});
    let path = format!("{CHANGES}/{id}/submit");
    t.ops.send("POST", &path, Some(body), false).await
}

pub fn state(moves: &Value) -> &str {
    moves["moves"][0]["state"].as_str().unwrap_or_default()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_declined_closing_leaves_the_access_as_it_was(pool: PgPool) {
    let t = routed(pool).await;
    let mut drafter = Manager::drafter(&t).await;
    let (team, account, grant) = held(&t, t.sites[0]).await;
    let id = closing(&t, team, &day(3)).await;

    let (status, kept) = drafter
        .choose(&t, &id, grant, Some(("WORKPLACE", t.workplaces[0])))
        .await;
    assert_eq!(status, StatusCode::OK, "{kept}");
    assert_eq!(state(&kept), "MOVES", "{kept}");
    // The draft keeps it.
    assert_eq!(drafter.moves(&id).await.1, kept);

    let (status, sent) = submit(&t, &id).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    assert_eq!(sent["status"], "IN_APPROVAL");
    assert_eq!(
        places(&t, account).await,
        [team],
        "nothing before the closing"
    );

    let approver = approver(&t).await;
    let read = document(&t, &approver, &id).await;
    let told = &read["access_moves"][0];
    assert_eq!(told["state"], "MOVES", "{read}");
    assert!(
        told["to_name"].is_string() && told["code"].is_null(),
        "{told}"
    );

    let step = sent["approvalSteps"][0]["id"].as_str().unwrap();
    let path = format!("{CHANGES}/{id}/approval-steps/{step}/decision");
    let no = json!({"decision": "REJECTED", "memo": "Not this year"});
    let (status, declined) = approver.send("POST", &path, Some(no), false).await;
    assert_eq!(status, StatusCode::OK, "{declined}");
    assert_eq!(declined["status"], "REJECTED", "{declined}");
    assert_eq!(places(&t, account).await, [team]);
    assert_eq!(drafter.moves(&id).await.1, json!({"moves": []}));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_access_moves_on_the_day_wherever_the_date_goes_and_a_cancelled_closing_takes_nothing(
    pool: PgPool,
) {
    let t = tenant(pool).await;
    let mut drafter = Manager::drafter(&t).await;
    let there = ("WORKPLACE", t.workplaces[0]);

    let (team, account, grant) = held(&t, t.sites[0]).await;
    let id = closing(&t, team, &day(7)).await;
    drafter.choose(&t, &id, grant, Some(there)).await;
    let (status, sent) = submit(&t, &id).await;
    assert_eq!(
        (status, &sent["status"]),
        (StatusCode::OK, &json!("APPROVED")),
        "{sent}"
    );
    let path = format!("{CHANGES}/{id}/cancel");
    let why = json!({"reason": "Not this year"});
    let (status, body) = t.ops.send("POST", &path, Some(why), false).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let week = today() + Duration::days(7);
    assert_eq!(apply_due_org_changes(&t.owner, week).await, Ok(0));
    assert_eq!(places(&t, account).await, [team]);

    let id = closing(&t, team, &day(7)).await;
    drafter.choose(&t, &id, grant, Some(there)).await;
    submit(&t, &id).await;
    let (status, body) = redate(&t, &id, &day(9)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(apply_due_org_changes(&t.owner, week).await, Ok(0));
    assert_eq!(
        places(&t, account).await,
        [team],
        "its first date is not its day any more"
    );
    let later = today() + Duration::days(9);
    assert_eq!(apply_due_org_changes(&t.owner, later).await, Ok(1));
    assert_eq!(places(&t, account).await, [t.workplaces[0]]);
    let (_, moves) = drafter.moves(&id).await;
    assert_eq!(state(&moves), "MOVED", "{moves}");
    assert_eq!(drafter.waiting().await, [""; 0]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn of_two_closings_of_one_department_only_the_one_that_happens_moves_its_access(
    pool: PgPool,
) {
    let t = tenant(pool).await;
    let mut drafter = Manager::drafter(&t).await;
    let (team, account, grant) = held(&t, t.sites[0]).await;
    let first = closing(&t, team, &day(3)).await;
    let second = closing(&t, team, &day(5)).await;
    drafter
        .choose(&t, &first, grant, Some(("WORKPLACE", t.workplaces[0])))
        .await;
    drafter
        .choose(&t, &second, grant, Some(("WORKPLACE", t.workplaces[1])))
        .await;
    for id in [&first, &second] {
        let (status, sent) = submit(&t, id).await;
        assert_eq!(status, StatusCode::OK, "{sent}");
    }
    let on = today() + Duration::days(3);
    assert_eq!(apply_due_org_changes(&t.owner, on).await, Ok(1));
    assert_eq!(places(&t, account).await, [t.workplaces[0]]);
    let later = today() + Duration::days(5);
    assert_eq!(apply_due_org_changes(&t.owner, later).await, Ok(0));
    assert_eq!(places(&t, account).await, [t.workplaces[0]]);
    assert_eq!(drafter.moves(&second).await.1, json!({"moves": []}));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn access_nobody_chose_for_ends_with_the_department_and_becomes_a_task(pool: PgPool) {
    let t = tenant(pool).await;
    let (team, account, grant) = held(&t, t.sites[0]).await;
    let above = t.dept("Above", t.sites[0]).await;
    let (covering, _) = holds(&t, above, ("hr_basic", &["view"])).await;
    let inner = t.dept("Inner", above).await;
    let id = closing(&t, team, &day(0)).await;
    let (status, sent) = submit(&t, &id).await;
    assert_eq!(
        (status, &sent["status"]),
        (StatusCode::OK, &json!("APPLIED")),
        "{sent}"
    );
    assert!(places(&t, account).await.is_empty());

    // Whoever manages access gives it anew, once.
    let mut drafter = Manager::drafter(&t).await;
    assert_eq!(drafter.waiting().await, std::slice::from_ref(&id));
    let (_, open) = drafter.moves(&id).await;
    assert_eq!(state(&open), "NOT_MOVED", "{open}");
    assert_eq!(open["moves"][0]["code"], "undecided");
    let there = ("WORKPLACE", t.workplaces[1]);
    let (status, moved) = drafter.choose(&t, &id, grant, Some(there)).await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(state(&moved), "MOVED", "{moved}");
    assert_eq!(places(&t, account).await, [t.workplaces[1]]);
    assert_eq!(drafter.waiting().await, [""; 0]);
    let (status, again) = drafter.choose(&t, &id, grant, Some(there)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{again}");
    assert_eq!(code(&again), "lifecycle.refuse.stale_version");

    // Access through a department above was not given on the one that closes.
    let id = closing(&t, inner, &day(0)).await;
    assert_eq!(drafter.moves(&id).await.1, json!({"moves": []}));
    submit(&t, &id).await;
    assert_eq!(places(&t, covering).await, [above]);
    assert_eq!(drafter.waiting().await, [""; 0]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_approved_closing_says_in_its_document_why_access_was_not_moved(pool: PgPool) {
    let t = routed(pool).await;
    let (team, account, _) = held(&t, t.sites[0]).await;
    let id = closing(&t, team, &day(0)).await;
    let (_, sent) = submit(&t, &id).await;
    assert_eq!(decided(&t, &sent).await["status"], "APPROVED", "{sent}");
    let next = today() + Duration::days(1);
    assert_eq!(apply_due_org_changes(&t.owner, next).await, Ok(1));
    assert!(places(&t, account).await.is_empty());
    let read = document(&t, &t.ops, &id).await;
    let told = &read["access_moves"][0];
    assert_eq!(
        (&told["state"], &told["code"]),
        (&json!("NOT_MOVED"), &json!("undecided")),
        "{read}"
    );
}
