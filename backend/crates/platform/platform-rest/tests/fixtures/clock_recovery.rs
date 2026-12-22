// SPDX-License-Identifier: LicenseRef-Proprietary
//! A tenant, one employee and two independently granted clock recovery operators.
use super::{fixture::Harness, operator_proof, recovery};
use console_kernel_core::UserId;
use console_platform_test_support::soft_passkey::SoftKey;
use http::StatusCode;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use uuid::Uuid;

/// What the host's recovery job writes in place of an operator.
pub(super) const APPLY: &str = "UPDATE clock_recovery_requests SET applied_at=now(), invalidated_lines=preview_lines WHERE id=$1";

pub(super) struct Operator {
    pub(super) id: UserId,
    pub(super) key: SoftKey,
    pub(super) token: String,
}

/// A tenant with one employee and two independently granted recovery operators.
pub(super) struct Recovery {
    pub(super) h: Harness,
    pub(super) org: Uuid,
    pub(super) employee: Uuid,
    pub(super) a: Operator,
    pub(super) b: Operator,
}

impl Recovery {
    pub(super) async fn new(owner: PgPool) -> Self {
        let h = Harness::new(owner).await;
        let org = h.onboard("clock-recovery").await;
        let mut operators = Vec::new();
        for _ in 0..2 {
            let (id, key, token) = recovery::operator(&h).await;
            grant(&h, id).await;
            operators.push(Operator { id, key, token });
        }
        let b = operators.pop().unwrap();
        let a = operators.pop().unwrap();
        let employee = employee(&h, org, "clock-test").await;
        Self {
            h,
            org,
            employee,
            a,
            b,
        }
    }

    pub(super) fn uri(&self, rid: Uuid) -> String {
        format!("/api/platform/orgs/{}/clock-recovery/{rid}", self.org)
    }

    pub(super) async fn open(&mut self, rid: Uuid, employee: Uuid) -> (StatusCode, Value) {
        let step_up = proof(
            &self.h,
            self.org,
            rid,
            &mut self.a,
            &format!("open:{employee}:2026-12-01"),
        )
        .await;
        let body = json!({"employee_id":employee,"work_date":"2026-12-01","step_up":step_up});
        self.h
            .send_as("POST", &self.uri(rid), body, &self.a.token)
            .await
    }

    /// The host's preview: the digest an approval must name.
    pub(super) async fn review(&self, rid: Uuid) -> String {
        let reviewed = "a".repeat(64);
        sqlx::query("UPDATE clock_recovery_requests SET review_hash=$2,missing_events=2,preview_lines=1,reviewed_at=clock_timestamp() WHERE id=$1")
            .bind(rid).bind(&reviewed).execute(&self.h.owner).await.unwrap();
        reviewed
    }

    pub(super) async fn scope(&self, rid: Uuid) -> (Option<Uuid>, Option<time::Date>) {
        sqlx::query_as("SELECT employee_id, work_date FROM clock_recovery_requests WHERE id=$1")
            .bind(rid)
            .fetch_one(&self.h.owner)
            .await
            .unwrap()
    }
}

/// `operator` approves `hash` with a proof bound to that same hash.
pub(super) async fn approve(
    h: &Harness,
    org: Uuid,
    rid: Uuid,
    operator: &mut Operator,
    hash: &str,
) -> (StatusCode, Value) {
    let step_up = proof(h, org, rid, operator, &format!("approve:{hash}")).await;
    h.send_as(
        "POST",
        &format!("/api/platform/orgs/{org}/clock-recovery/{rid}/approve"),
        json!({"review_hash":hash,"step_up":step_up}),
        &operator.token,
    )
    .await
}

pub(super) async fn grant(h: &Harness, user: UserId) {
    let granted = sqlx::query(
        "INSERT INTO clock_recovery_grants(person_ref,user_id,credential_row_id,expires_at)
        SELECT gen_random_uuid(),user_id,id,now()+interval '1 hour' FROM auth_webauthn_credentials WHERE user_id=$1",
    )
    .bind(user.as_uuid())
    .execute(&h.owner)
    .await
    .unwrap();
    assert_eq!(granted.rows_affected(), 1);
}

pub(super) async fn employee(h: &Harness, org: Uuid, key: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO employees(org_id, company, name, source_filename, source_sheet, source_row, source_key, employment_status)
         VALUES ($1,'Fixture','Fixture','test','test',1,$2,'ACTIVE') RETURNING id",
    )
    .bind(org)
    .bind(key)
    .fetch_one(&h.owner)
    .await
    .unwrap()
}

pub(super) async fn proof(
    h: &Harness,
    org: Uuid,
    rid: Uuid,
    operator: &mut Operator,
    action: &str,
) -> Value {
    let binding = Sha256::digest(format!("clock_recovery:{org}:{rid}:{action}"))
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    operator_proof::proof(
        &h.owner,
        *operator.id.as_uuid(),
        &mut operator.key,
        rid,
        binding,
    )
    .await
}

pub(super) fn refused(result: (StatusCode, Value)) {
    assert_eq!(result.0, StatusCode::CONFLICT, "{}", result.1);
    assert_eq!(result.1["error"]["code"], "clock_recovery_refused");
}

/// Move a timestamp the guard keeps immutable back by `by`, as elapsed time would.
pub(super) async fn backdate(h: &Harness, rid: Uuid, opened: bool, by: &str) {
    let mut tx = h.owner.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(if opened {
        "UPDATE clock_recovery_requests SET opened_at=opened_at-$2::interval WHERE id=$1"
    } else {
        "UPDATE clock_recovery_requests SET approved_at=approved_at-$2::interval WHERE id=$1"
    })
    .bind(rid)
    .bind(by)
    .execute(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

pub(super) async fn guard_refusal(h: &Harness, rid: Uuid) -> String {
    let error = sqlx::query(APPLY)
        .bind(rid)
        .execute(&h.owner)
        .await
        .unwrap_err();
    error.as_database_error().unwrap().message().to_owned()
}

pub(super) async fn runtime(owner: &PgPool) -> PgPool {
    PgPoolOptions::new()
        .max_connections(1)
        .after_connect(|conn, _| {
            Box::pin(async move {
                sqlx::query("SET ROLE console_rt").execute(conn).await?;
                Ok(())
            })
        })
        .connect_with(owner.connect_options().as_ref().clone())
        .await
        .unwrap()
}

/// One audit row as the tenant reads it: action, actor, source and after-snapshot.
pub(super) type AuditRow = (String, Option<Uuid>, String, Option<Value>);

/// The tenant's own audit read: the runtime role, armed for the tenant only.
/// Every row must name the vendor and only the vendor, never the operator.
pub(super) async fn tenant_audit(owner: &PgPool, org: Uuid, rid: Uuid) -> Vec<AuditRow> {
    let vendor: String = sqlx::query_scalar(
        "SELECT name FROM organizations WHERE id='00000000-0000-0000-0000-00000000face'",
    )
    .fetch_one(owner)
    .await
    .unwrap();
    let rt = runtime(owner).await;
    let mut tx = rt.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    type Read = (
        String,
        Option<Uuid>,
        String,
        String,
        Option<Value>,
        Option<String>,
    );
    let rows: Vec<Read> = sqlx::query_as(
        "SELECT action, actor, concat_ws(' ', principal_type, actor_kind, outcome), source, after_snap, actor_display
         FROM ordinary_audit_register
         WHERE target_type='clock_recovery_request' AND target_id=$1 ORDER BY created_at, id",
    )
    .bind(rid.to_string())
    .fetch_all(tx.as_mut())
    .await
    .unwrap();
    rows.into_iter()
        .map(|(action, actor, kinds, source, after, display)| {
            let kind = if actor.is_some() {
                "SUPPORT_OPERATOR"
            } else {
                "SYSTEM"
            };
            assert_eq!(kinds, format!("{kind} {kind} ALLOWED"));
            assert_eq!(display.as_ref(), Some(&vendor), "{action}");
            (action, actor, source, after)
        })
        .collect()
}

pub(super) fn row(
    action: &str,
    actor: Option<&Operator>,
    source: &str,
    after: Option<Value>,
) -> AuditRow {
    (
        format!("platform.clock_recovery.{action}"),
        actor.map(|operator| *operator.id.as_uuid()),
        source.to_owned(),
        after,
    )
}

/// The platform's own trail for one request.
pub(super) async fn platform_audit(owner: &PgPool, rid: Uuid) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT action FROM audit_events WHERE org_id='00000000-0000-0000-0000-00000000face'
         AND target_type='clock_recovery_request' AND target_id=$1 ORDER BY created_at, id",
    )
    .bind(rid.to_string())
    .fetch_all(owner)
    .await
    .unwrap()
}

/// Hold `tx` open long enough that its start and the statement clock differ.
pub(super) async fn outlast_start(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>) {
    sqlx::query("SELECT pg_sleep(0.2)")
        .execute(tx.as_mut())
        .await
        .unwrap();
}

/// Whether each row `tx` wrote for `rid` is stamped when written, not when `tx` began.
pub(super) async fn stamped_when_written(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    rid: Uuid,
    action: &str,
) -> Vec<bool> {
    sqlx::query_scalar(
        "SELECT created_at >= now() + interval '0.2 seconds' FROM audit_events
         WHERE target_type='clock_recovery_request' AND target_id=$1 AND action=$2",
    )
    .bind(rid.to_string())
    .bind(format!("platform.clock_recovery.{action}"))
    .fetch_all(tx.as_mut())
    .await
    .unwrap()
}
