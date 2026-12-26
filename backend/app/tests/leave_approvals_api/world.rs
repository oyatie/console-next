// SPDX-License-Identifier: LicenseRef-Proprietary
//! One company with a lead, a requester and teammates, and the calls the approval inbox takes.
use crate::{people, seed, support};
use console_app::{AppConfig, AppState, DatabaseDependency, build_router};
use console_kernel_core::{BranchId, OrgId, UserId};
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use support::{call_json, gen_keys, role_pool, token_for};
use uuid::Uuid;

pub(crate) const RELEASED: &str = "approvals,leave-approval-grants";
pub(crate) const PENDING: &str = "/api/v1/approvals?box=pending&source=leave";

/// A tenant with its people, the router with leave approval released, and the owner's pool.
pub(crate) struct World {
    pub(crate) owner: PgPool,
    pub(crate) app: axum::Router,
    pub(crate) keys: (String, String),
    pub(crate) requester: String,
    pub(crate) teammate: String,
    pub(crate) lead: String,
}

/// The nodes a grant can be scoped to.
pub(crate) enum Scope {
    Tenant,
    Entity(Uuid),
    Workplace(Uuid),
    Unit(Uuid),
}

pub(crate) fn config((priv_pem, pub_pem): &(String, String), toggles: &str) -> AppConfig {
    AppConfig::from_pairs([
        ("CONSOLE_JWT_ISSUER", "console-platform-auth".into()),
        ("CONSOLE_JWT_AUDIENCE", "console-api".into()),
        ("CONSOLE_JWT_PUBLIC_KEY_PEM", pub_pem.to_owned()),
        // Passkeys at the soft keys' relying party, so a step-up a test signs verifies.
        ("CONSOLE_JWT_PRIVATE_KEY_PEM", priv_pem.to_owned()),
        ("CONSOLE_WEBAUTHN_RP_ID", "example.com".into()),
        (
            "CONSOLE_WEBAUTHN_RP_ORIGIN",
            "https://auth.example.com".into(),
        ),
        ("CONSOLE_RELEASE_TOGGLES", toggles.to_owned()),
    ])
    .unwrap()
}

pub(crate) fn router(
    rt: PgPool,
    leave_cmd: PgPool,
    keys: &(String, String),
    toggles: &str,
) -> axum::Router {
    build_router(
        AppState::new(config(keys, toggles), DatabaseDependency::Postgres(rt))
            .unwrap()
            .with_leave_command_database(leave_cmd),
    )
}

pub(crate) async fn world(owner: PgPool) -> World {
    let keys = gen_keys();
    let fx = seed::seed_leave_fixture(&owner, &keys.0, &keys.1).await;
    let app = router(
        role_pool(&owner, "console_rt").await,
        role_pool(&owner, "console_leave_cmd").await,
        &keys,
        RELEASED,
    );
    let users: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, display_name FROM users WHERE org_id = $1 AND employee_id IS NOT NULL",
    )
    .bind(OrgId::one().as_uuid())
    .fetch_all(&owner)
    .await
    .unwrap();
    let mut lead = None;
    for (id, name) in users {
        people::bind_user_to_distinct_person(&owner, UserId::from_uuid(id)).await;
        if name == "TeamLead" {
            lead = Some(UserId::from_uuid(id));
        }
    }
    balance(&owner, "%", 15).await;
    let branch: Uuid = one(&owner, "SELECT id FROM branches WHERE org_id = $1").await;
    let lead = token(
        &owner,
        &keys,
        lead.unwrap(),
        "ADMIN",
        vec![BranchId::from_uuid(branch)],
    )
    .await;
    World {
        app,
        keys,
        requester: fx.t_a,
        teammate: fx.t_mate,
        lead,
        owner,
    }
}

pub(crate) async fn token(
    owner: &PgPool,
    keys: &(String, String),
    user: UserId,
    role: &str,
    branches: Vec<BranchId>,
) -> String {
    token_for(
        owner,
        &keys.0,
        &keys.1,
        OrgId::one(),
        user,
        vec![role.into()],
        branches,
    )
    .await
}

/// One value of the fixture tenant.
pub(crate) async fn one<T>(owner: &PgPool, sql: &'static str) -> T
where
    T: Send + Unpin + sqlx::Type<sqlx::Postgres> + for<'r> sqlx::Decode<'r, sqlx::Postgres>,
{
    sqlx::query_scalar(sql)
        .bind(OrgId::one().as_uuid())
        .fetch_one(owner)
        .await
        .unwrap()
}

/// Days left to the people named `name`, if anybody entered them; only the leave commands may write it.
pub(crate) async fn balance(owner: &PgPool, name: &str, days: impl Into<Option<i32>>) {
    let mut tx = owner.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1::text, true)")
        .bind(OrgId::one().as_uuid())
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("SET LOCAL ROLE console_leave_definer")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE employees SET leave_accrued = $2, leave_used = 0, leave_remaining = $2 WHERE org_id = $1 AND name LIKE $3")
        .bind(OrgId::one().as_uuid()).bind(days.into()).bind(name).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
}

/// Both departments under the one workplace, so a department grant reaches its people.
pub(crate) async fn place_units(owner: &PgPool) {
    set(owner, "INSERT INTO org_unit_placements (org_id, org_unit_id, legal_entity_id, workplace_id, valid_from, change_mode, command_id) \
        SELECT u.org_id, u.id, w.legal_entity_id, w.id, '2020-01-01', 'MIGRATION', gen_random_uuid() \
          FROM org_units u JOIN workplaces w ON w.org_id = u.org_id WHERE u.org_id = $1").await;
}

pub(crate) async fn set(owner: &PgPool, sql: &'static str) {
    sqlx::query(sql)
        .bind(OrgId::one().as_uuid())
        .execute(owner)
        .await
        .unwrap();
}

impl World {
    pub(crate) async fn call(
        &self,
        token: &str,
        method: &str,
        uri: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let (status, _, body) =
            call_json(self.app.clone(), method, uri, Some(token), body, &[]).await;
        (status, body)
    }

    /// An account that holds only leave approval, at one node.
    pub(crate) async fn approver(&self, name: &str, scope: &Scope) -> String {
        let (user, token) = self.unlinked_approver(name, scope).await;
        people::bind_user_to_distinct_person(&self.owner, user).await;
        token
    }

    /// The same, its account not linked to a person yet.
    pub(crate) async fn unlinked_approver(&self, name: &str, scope: &Scope) -> (UserId, String) {
        let user = UserId::new();
        sqlx::query(
            "INSERT INTO users (id, display_name, roles, org_id) VALUES ($1, $2, '{MEMBER}', $3)",
        )
        .bind(user.as_uuid())
        .bind(name)
        .bind(OrgId::one().as_uuid())
        .execute(&self.owner)
        .await
        .unwrap();
        let lead: Uuid = one(
            &self.owner,
            "SELECT id FROM users WHERE org_id = $1 AND display_name = 'TeamLead'",
        )
        .await;
        let role = Uuid::new_v4();
        let (kind, entity, workplace, unit) = match scope {
            Scope::Tenant => ("TENANT", None, None, None),
            Scope::Entity(id) => ("LEGAL_ENTITY", Some(*id), None, None),
            Scope::Workplace(id) => ("WORKPLACE", None, Some(*id), None),
            Scope::Unit(id) => ("DEPARTMENT", None, None, Some(*id)),
        };
        sqlx::query("INSERT INTO access_roles (org_id, id, name_ko, status, version, created_by) VALUES ($1, $2, $2::text, 'ACTIVE', 1, $3)")
            .bind(OrgId::one().as_uuid()).bind(role).bind(lead).execute(&self.owner).await.unwrap();
        sqlx::query("INSERT INTO access_role_versions (org_id, role_id, version, name_ko, status, change_mode, created_by) VALUES ($1, $2, 1, $2::text, 'ACTIVE', 'SETUP', $3)")
            .bind(OrgId::one().as_uuid()).bind(role).bind(lead).execute(&self.owner).await.unwrap();
        sqlx::query("INSERT INTO access_role_lines (org_id, role_id, version, domain, levels) VALUES ($1, $2, 1, 'leave', '{approve}')")
            .bind(OrgId::one().as_uuid()).bind(role).execute(&self.owner).await.unwrap();
        sqlx::query("INSERT INTO access_grants (org_id, account_id, role_id, scope_kind, legal_entity_id, workplace_id, org_unit_id, valid_from, effective_in_setup, change_mode, reason_code, granted_by) VALUES ($1, $2, $3, $4, $5, $6, $7, now() - interval '1 day', true, 'SETUP', 'TEST', $8)")
            .bind(OrgId::one().as_uuid()).bind(user.as_uuid()).bind(role).bind(kind).bind(entity).bind(workplace).bind(unit).bind(lead)
            .execute(&self.owner).await.unwrap();
        let token = token(&self.owner, &self.keys, user, "MEMBER", vec![]).await;
        (user, token)
    }

    /// `token`'s own request, through the employee's own page; its approval id.
    pub(crate) async fn request(
        &self,
        token: &str,
        start: &str,
        end: &str,
        period: Option<&str>,
    ) -> String {
        let mut body = json!({ "idempotency_key": Uuid::new_v4(), "leave_type": "annual", "start_date": start, "end_date": end });
        if let Some(period) = period {
            body["leave_type"] = json!("half_day");
            body["partial_day_period"] = json!(period);
        }
        let (status, made) = self
            .call(token, "POST", "/api/v2/leave/requests", Some(body))
            .await;
        assert_eq!(status, StatusCode::CREATED, "{made}");
        format!("leave:{}", made["id"].as_str().unwrap())
    }

    pub(crate) async fn open(&self, token: &str, id: &str) -> Value {
        let (status, document) = self
            .call(token, "GET", &format!("/api/v1/approvals/{id}"), None)
            .await;
        assert_eq!(status, StatusCode::OK, "{document}");
        document
    }

    pub(crate) async fn decide(
        &self,
        token: &str,
        id: &str,
        seen: &Value,
        decision: &str,
        opinion: &str,
    ) -> (StatusCode, Value) {
        let body = json!({ "decision": decision, "seen_fingerprint": seen["fingerprint"], "opinion": opinion });
        self.call(
            token,
            "POST",
            &format!("/api/v1/approvals/{id}/decision"),
            Some(body),
        )
        .await
    }

    /// What became of each request approved at once, as `(id, revision, charge shown)` rows.
    pub(crate) async fn bulk(&self, token: &str, shown: &[(&str, i64, &str)]) -> Vec<String> {
        let items: Vec<_> = shown
            .iter()
            .map(|(id, revision, charge)| {
                json!({ "id": id, "revision": revision, "decision": "APPROVE", "charge_units": charge })
            })
            .collect();
        let body = Some(json!({ "items": items }));
        let (status, result) = self
            .call(token, "POST", "/api/v1/approvals/bulk-decision", body)
            .await;
        assert_eq!(status, StatusCode::OK, "{result}");
        let results = result["results"].as_array().unwrap().iter();
        results
            .map(|r| r["error_code"].as_str().or(r["document_status"].as_str()))
            .map(|outcome| outcome.unwrap().to_owned())
            .collect()
    }

    /// The one row the pending box lists.
    pub(crate) async fn listed(&self, token: &str) -> Value {
        let (_, page) = self.call(token, "GET", PENDING, None).await;
        assert_eq!(page["items"].as_array().unwrap().len(), 1, "{page}");
        page["items"][0].clone()
    }

    pub(crate) async fn pending(&self, token: &str) -> Vec<String> {
        let (status, page) = self.call(token, "GET", PENDING, None).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_str().unwrap().to_owned())
            .collect()
    }

    /// The request's status and the whole days its person has used.
    pub(crate) async fn status(&self, id: &str) -> (String, i64) {
        sqlx::query_as("SELECT r.status, e.leave_used::bigint FROM leave_requests r JOIN employees e ON e.id = r.subject_employee_id WHERE r.id = $1")
            .bind(Uuid::parse_str(id.trim_start_matches("leave:")).unwrap()).fetch_one(&self.owner).await.unwrap()
    }
}

pub(crate) fn code(body: &Value) -> &str {
    body["error"]["code"].as_str().unwrap_or_default()
}

/// Whether anybody comes to wait for a table that a test holds, looking this many times.
pub async fn waits_for(w: &World, table: &str, looks: usize) -> bool {
    for _ in 0..looks {
        let waits: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_locks WHERE NOT granted AND relation = $1::regclass \
               AND database = (SELECT oid FROM pg_database WHERE datname = current_database()))",
        )
        .bind(table)
        .fetch_one(&w.owner)
        .await
        .unwrap();
        if waits {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    false
}
