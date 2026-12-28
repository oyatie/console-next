// SPDX-License-Identifier: LicenseRef-Proprietary
//! Rows past their retention are emptied by the daily job, and by nobody else unnoticed.
use super::*;
use console_kernel_core::{AuditClassification, AuditRequestContext};
use console_platform_audit_chain::{
    ROWS_A_DAY, empty_expired_rows, empty_next, everyone, overdue_days,
};
use serde_json::{Value, json};

const TWO_YEARS: i32 = 365 * 2 + 10;
const THREE_YEARS: i32 = 365 * 3 + 10;

struct Company {
    owner: PgPool,
    rt: PgPool,
    id: Uuid,
    user: Uuid,
    signer: Arc<dyn SealSigner>,
}

impl Company {
    async fn new(owner: PgPool) -> Self {
        let id = *OrgId::one().as_uuid();
        let (_, user) = seed_tenant(&owner, id, "A").await;
        sqlx::query("UPDATE users SET display_name = 'Morgan Lee' WHERE id = $1")
            .bind(user)
            .execute(&owner)
            .await
            .unwrap();
        Self {
            rt: runtime_role_pool(&owner).await,
            signer: external_signer_from(Arc::new(CustodyStub::generate()), "external:active"),
            owner,
            id,
            user,
        }
    }

    fn org(&self) -> OrgId {
        OrgId::from_uuid(self.id)
    }

    /// A row of the program's own writer, made so many days old, with a name in every place that can hold one.
    async fn row(&self, action: &str, after: Value, days: i32) -> Uuid {
        let event = AuditEvent::new(
            Some(UserId::from_uuid(self.user)),
            AuditAction::new(action).unwrap(),
            "employee",
            "employee-1",
            TraceContext::generate(),
            OffsetDateTime::now_utc(),
        )
        .with_org(self.org())
        .with_snapshots(Some(json!({"name": "Morgan Lee"})), Some(after))
        .with_request_context(AuditRequestContext {
            ip: Some("203.0.113.7".to_owned()),
            user_agent: Some("Browser".to_owned()),
            auth_method: None,
            device: Some("Laptop".to_owned()),
        })
        .with_classification(AuditClassification {
            reason: Some("Asked by Morgan Lee".to_owned()),
            ..AuditClassification::default()
        });
        let id = *event.id.as_uuid();
        with_audit(&self.rt, event, |_tx| {
            Box::pin(async { Ok::<_, DbError>(()) })
        })
        .await
        .unwrap();
        let mut tx = self.owner.begin().await.unwrap();
        tamper_prelude(&mut tx).await;
        sqlx::query(
            "UPDATE audit_events SET occurred_at = now() - make_interval(days => $2), created_at = now() - make_interval(days => $2) WHERE id = $1",
        )
        .bind(id)
        .bind(days)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    async fn looked(&self, days: i32) -> Uuid {
        self.row("employee.read", json!({"self_read": false}), days)
            .await
    }

    async fn seal(&self) {
        let now = db_now(&self.owner).await;
        while seal_org_once(&self.rt, self.org(), &self.signer, now, &immediate())
            .await
            .unwrap()
            .is_some()
        {}
    }

    async fn empty(&self) -> usize {
        empty_expired_rows(&self.rt, self.org(), Some(&self.signer))
            .await
            .unwrap()
    }

    /// The whole day of the job: every company, batch after batch.
    async fn day(&self) {
        let (mut waiting, mut left) = (everyone(&self.rt).await.unwrap(), ROWS_A_DAY);
        while !waiting.is_empty() {
            empty_next(&self.rt, Some(&self.signer), &mut waiting, &mut left).await;
        }
    }

    async fn verdict(&self) -> ChainReportKind {
        let now = db_now(&self.owner).await;
        verify_org_chain(&self.rt, self.org(), &self.signer, now, &immediate())
            .await
            .unwrap()
            .kind
    }

    async fn whole(&self, id: Uuid) -> bool {
        let row: Value = sqlx::query_scalar(
            "SELECT to_jsonb(a) - 'emptied_at' || jsonb_build_object('decision_snapshot', audit_decision(setting_set, decision_snapshot))
               FROM audit_events a WHERE id = $1",
        )
        .bind(id)
        .fetch_one(&self.owner)
        .await
        .unwrap();
        let named = row.to_string().contains("Morgan Lee");
        for column in ["ip", "user_agent", "device", "actor_display", "reason"] {
            assert_eq!(row[column].is_null(), !named, "{column} of {row}");
        }
        assert_ne!(
            row["decision_snapshot"],
            json!({}),
            "the versions in force stay"
        );
        named
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn rows_past_their_retention_lose_their_names_and_the_chain_still_verifies(owner: PgPool) {
    let c = Company::new(owner).await;
    let subject = Uuid::new_v4();
    let looked = c
        .row(
            "employee.export",
            json!({"self_read": false, "subject_ids": [subject], "subject_count": 1, "export_purpose": "AUDIT",
                "period": {"from": "2023-01-01"}, "note": "for Morgan Lee", "names": ["Morgan Lee"]}),
            TWO_YEARS,
        )
        .await;
    let granted = c
        .row(
            "access.grants.apply",
            json!({"role_id": subject}),
            THREE_YEARS,
        )
        .await;
    let signed_in = c
        .row("auth.login", json!({"passkey_id": subject}), TWO_YEARS)
        .await;
    // Fixed words of the program, no name among them: what was tried, and why it was refused.
    let tried = json!({"attempt": "auth.otp.issue", "refusal_code": "works_elsewhere_too"});
    let refused = c
        .row("user.login.refused", tried.clone(), THREE_YEARS)
        .await;
    let kept = [
        c.looked(700).await,
        c.row("auth.login", json!({}), 700).await,
        c.row("auth.passkey.register", json!({}), THREE_YEARS).await,
        c.row("access.grants.apply", json!({}), TWO_YEARS).await,
        c.row("employee.update", json!({}), THREE_YEARS).await,
    ];
    c.seal().await;
    assert_eq!(c.verdict().await, ChainReportKind::Ok);

    // Three stay on their page; the look loses a name in its values and counts as ten.
    assert_eq!(c.empty().await, 13);

    for id in [looked, signed_in, granted, refused] {
        assert!(!c.whole(id).await);
    }
    for id in kept {
        assert!(c.whole(id).await);
    }
    let (actor, action, target, after): (Uuid, String, String, Value) = sqlx::query_as(
        "SELECT actor, action, target_id, after_snap FROM audit_events WHERE id = $1",
    )
    .bind(looked)
    .fetch_one(&c.owner)
    .await
    .unwrap();
    assert_eq!(
        (actor, &*action, &*target),
        (c.user, "employee.export", "employee-1")
    );
    assert_eq!(
        after,
        json!({"self_read": false, "subject_ids": [subject], "subject_count": 1, "export_purpose": "AUDIT",
            "period": {"from": "2023-01-01"}, "note": null, "names": [null]})
    );
    let still: Value = sqlx::query_scalar("SELECT after_snap FROM audit_events WHERE id = $1")
        .bind(refused)
        .fetch_one(&c.owner)
        .await
        .unwrap();
    assert_eq!(still, tried);
    assert_eq!(c.verdict().await, ChainReportKind::Ok);
    assert_eq!(c.empty().await, 0);
    let told: Vec<Value> = sqlx::query_scalar(
        "SELECT after_snap FROM audit_events WHERE org_id = $1 AND action = 'audit.rows.emptied' ORDER BY after_snap ->> 'rule'",
    )
    .bind(c.id)
    .fetch_all(&c.owner)
    .await
    .unwrap();
    assert_eq!(
        told,
        [
            json!({"rule": "audit.access_log.retention", "years": 2, "rows": 2}),
            json!({"rule": "audit.permission_change.retention", "years": 3, "rows": 2}),
        ]
    );
    c.seal().await;
    assert_eq!(c.verdict().await, ChainReportKind::Ok);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_row_that_somebody_else_emptied_is_found(owner: PgPool) {
    let c = Company::new(owner).await;
    c.looked(TWO_YEARS).await;
    c.seal().await;
    // Whoever writes to the database can run the same steps, but signs with a key of their own.
    let stranger = external_signer_from(Arc::new(CustodyStub::generate()), "external:active");
    let emptied = empty_expired_rows(&c.rt, c.org(), Some(&stranger)).await;
    assert_eq!(emptied.unwrap(), 1);
    assert_eq!(c.verdict().await, ChainReportKind::BatchHashMismatch);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_emptied_row_that_was_changed_since_is_found(owner: PgPool) {
    let c = Company::new(owner).await;
    let id = c.looked(TWO_YEARS).await;
    c.seal().await;
    assert_eq!(c.empty().await, 1);
    for (change, back) in [
        (
            "UPDATE audit_events SET target_id = 'employee-2' WHERE id = $1",
            "UPDATE audit_events SET target_id = 'employee-1' WHERE id = $1",
        ),
        (
            "UPDATE audit_events SET emptied_at = NULL WHERE id = $1",
            "UPDATE audit_events SET emptied_at = (SELECT emptied_at FROM audit_expiries) WHERE id = $1",
        ),
    ] {
        owner_tamper_uuid(&c.owner, change, id).await;
        assert_eq!(
            c.verdict().await,
            ChainReportKind::BatchHashMismatch,
            "{change}"
        );
        owner_tamper_uuid(&c.owner, back, id).await;
        assert_eq!(c.verdict().await, ChainReportKind::Ok);
    }
    owner_tamper_uuid(
        &c.owner,
        "UPDATE audit_expiries SET years = 3 WHERE $1 = ANY(event_ids)",
        id,
    )
    .await;
    assert_eq!(c.verdict().await, ChainReportKind::BatchHashMismatch);
}

#[path = "expiry_acts.rs"]
mod acts;
#[path = "expiry_day.rs"]
mod day;
#[path = "expiry_left.rs"]
mod left;
#[path = "settings_once.rs"]
mod settings_once;
