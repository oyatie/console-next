// SPDX-License-Identifier: LicenseRef-Proprietary
//! Rows past their retention are emptied by the daily job, and by nobody else unnoticed.
use super::*;
use console_platform_audit_chain::{empty_expired_rows, empty_next, everyone};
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

    /// A row as it was written so many days ago, with a name in every place that can hold one.
    async fn row(&self, action: &str, after: Value, days: i32) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO audit_events (org_id, actor, actor_display, action, target_type, target_id, before_snap,
                 after_snap, trace_id, span_id, occurred_at, created_at, ip, user_agent, device, reason, row_hash_version)
             VALUES ($1, $2, 'Morgan Lee', $3, 'employee', 'employee-1', '{\"name\": \"Morgan Lee\"}', $4, repeat('a', 32),
                 repeat('b', 16), now() - make_interval(days => $5), now() - make_interval(days => $5), '203.0.113.7',
                 'Browser', 'Laptop', 'Asked by Morgan Lee', 2) RETURNING id",
        )
        .bind(self.id)
        .bind(self.user)
        .bind(action)
        .bind(after)
        .bind(days)
        .fetch_one(&self.owner)
        .await
        .unwrap()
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
            .0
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
            "SELECT to_jsonb(a) - 'emptied_at' FROM audit_events a WHERE id = $1",
        )
        .bind(id)
        .fetch_one(&self.owner)
        .await
        .unwrap();
        let named = row.to_string().contains("Morgan Lee");
        for column in ["ip", "user_agent", "device", "actor_display", "reason"] {
            assert_eq!(row[column].is_null(), !named, "{column} of {row}");
        }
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
    let kept = [
        c.looked(700).await,
        c.row("access.grants.apply", json!({}), TWO_YEARS).await,
        c.row("employee.update", json!({}), THREE_YEARS).await,
    ];
    c.seal().await;
    assert_eq!(c.verdict().await, ChainReportKind::Ok);

    assert_eq!(c.empty().await, 2);

    for id in [looked, granted] {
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
            json!({"rule": "audit.access_log.retention", "years": 2, "rows": 1}),
            json!({"rule": "audit.permission_change.retention", "years": 3, "rows": 1}),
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
    assert_eq!(emptied.unwrap(), (1, false));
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
            "UPDATE audit_events SET emptied_at = now() WHERE id = $1",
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

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_row_that_someone_still_needs_stays_whole(owner: PgPool) {
    let c = Company::new(owner).await;
    let id = c.looked(TWO_YEARS).await;
    let finding = "INSERT INTO governance_findings (org_id, detector_id, entity_type, entity_id, source_audit_event_id,
        score, severity, evidence) VALUES ($1, 'test.finding', 'audit_event', 'x', $2, 1, 'HIGH', '{}')";
    let review = "INSERT INTO audit_events (org_id, action, target_type, target_id, after_snap, trace_id, span_id, occurred_at)
        SELECT $1, 'access_log_review.start', 'access_log_review', 'tenant:month', jsonb_build_object('period',
            jsonb_build_object('from', created_at - interval '1 day', 'to', created_at + interval '1 day')),
            repeat('a', 32), repeat('b', 16), now() FROM audit_events WHERE id = $2";
    let hold = "SELECT audit_legal_hold_place($1, 'CASE-1', 'preservation order', 'investigation',
        (SELECT actor FROM audit_events WHERE id = $2), repeat('a', 32)::char(32), repeat('b', 16)::char(16), now())";
    let longer = "INSERT INTO tenant_setting_overrides (org_id, key, value, set_by, reason_code)
        SELECT $1, 'audit.access_log.retention', '3', actor, 'test' FROM audit_events WHERE id = $2";
    for (needed, settled) in [
        (finding, "UPDATE governance_findings SET status = 'REVIEWED', reviewed_by = (SELECT actor FROM audit_events
            WHERE id = $1), reviewed_at = now()"),
        (review, "INSERT INTO audit_events (org_id, action, target_type, target_id, trace_id, span_id, occurred_at)
            SELECT org_id, 'access_log_review.complete', 'access_log_review', 'tenant:month', repeat('a', 32),
                repeat('b', 16), now() FROM audit_events WHERE id = $1"),
        (hold, "UPDATE docs_evidence_legal_holds SET status = 'RELEASED', release_reason = 'closed',
            released_by = (SELECT actor FROM audit_events WHERE id = $1), released_at = now()"),
        (longer, "DELETE FROM tenant_setting_overrides WHERE org_id = (SELECT org_id FROM audit_events WHERE id = $1)"),
    ] {
        sqlx::query(needed).bind(c.id).bind(id).execute(&c.owner).await.unwrap();
        assert_eq!(c.empty().await, 0, "{needed}");
        assert!(c.whole(id).await);
        owner_tamper_uuid(&c.owner, settled, id).await;
    }
    assert_eq!(c.empty().await, 1);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_sealed_chain_without_its_signer_is_left_whole(owner: PgPool) {
    let c = Company::new(owner).await;
    let id = c.looked(TWO_YEARS).await;
    c.seal().await;
    let anchors = std::collections::BTreeMap::from([("external:down".to_owned(), vec![0; 32])]);
    let down: Arc<dyn SealSigner> = Arc::new(
        ExternalSealSigner::new(
            "external:down".to_owned(),
            Arc::new(UnreachableCustody),
            anchors,
        )
        .unwrap(),
    );
    for signer in [None, Some(&down)] {
        empty_expired_rows(&c.rt, c.org(), signer)
            .await
            .unwrap_err();
        let mut waiting = everyone(&c.rt).await.unwrap();
        empty_next(&c.rt, signer, &mut waiting).await;
        assert!(waiting.is_empty(), "tried again the next day");
        assert!(c.whole(id).await);
    }
    assert_eq!(c.verdict().await, ChainReportKind::Ok);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_company_sealed_only_later_is_sealed_as_it_is_then(owner: PgPool) {
    let c = Company::new(owner).await;
    let (first, second) = (c.looked(TWO_YEARS).await, c.looked(TWO_YEARS).await);
    let emptied = empty_expired_rows(&c.rt, c.org(), None).await.unwrap();
    assert_eq!(emptied, (2, false));
    let third = c.looked(TWO_YEARS).await;
    assert_eq!(c.empty().await, 1);
    for id in [first, second, third] {
        assert!(!c.whole(id).await);
    }
    c.seal().await;
    assert_eq!(c.verdict().await, ChainReportKind::Ok);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_rows_of_an_erased_company_are_emptied_on_their_own_date(owner: PgPool) {
    let c = Company::new(owner).await;
    let (due, later) = (c.looked(THREE_YEARS).await, c.looked(TWO_YEARS).await);
    // What a removal leaves: rows of a company that is no more, and how long it had to keep them.
    let mut tx = c.owner.begin().await.unwrap();
    tamper_prelude(&mut tx).await;
    sqlx::query(
        "WITH removed AS (INSERT INTO removed_companies (company_id, access_log_years, permission_change_years)
                 VALUES (gen_random_uuid(), 3, 3) RETURNING company_id)
         UPDATE audit_events SET org_id = company_id FROM removed WHERE id = ANY($1)",
    )
    .bind([due, later])
    .execute(&mut *tx)
    .await
    .unwrap();
    // More than one batch: the rest waits for the next tick.
    sqlx::query(
        "INSERT INTO audit_events (org_id, action, target_type, target_id, trace_id, span_id, occurred_at, created_at)
         SELECT org_id, action, target_type, n::text, trace_id, span_id, occurred_at, created_at
           FROM audit_events, generate_series(1, 500) n WHERE id = $1",
    )
    .bind(due)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let mut waiting = everyone(&c.rt).await.unwrap();
    empty_next(&c.rt, Some(&c.signer), &mut waiting).await;
    assert_eq!(waiting, [None]);
    empty_next(&c.rt, Some(&c.signer), &mut waiting).await;
    assert!(waiting.is_empty());
    assert!(!c.whole(due).await);
    assert!(c.whole(later).await);
    let told: Vec<Value> = sqlx::query_scalar(
        "SELECT after_snap FROM audit_events WHERE org_id = $1 AND action = 'audit.rows.emptied' ORDER BY created_at",
    )
    .bind(*OrgId::platform().as_uuid())
    .fetch_all(&c.owner)
    .await
    .unwrap();
    assert_eq!(told, [json!({"rows": 500}), json!({"rows": 1})]);
}

/// The only way to empty a row is the job's function, and that takes no row before its time.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_young_row_cannot_be_emptied(owner: PgPool) {
    let c = Company::new(owner).await;
    let id = c.looked(700).await;
    let mut tx = c.rt.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(c.id.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let refused = sqlx::query("SELECT audit_empty_rows('audit.access_log.retention', ARRAY[$1])")
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert!(refused.to_string().contains("not past its retention"));
    drop(tx);
    let mut tx = c.owner.begin().await.unwrap();
    sqlx::query("SET LOCAL app.audit_empty = 'on'")
        .execute(&mut *tx)
        .await
        .unwrap();
    let refused =
        sqlx::query("UPDATE audit_events SET ip = NULL, emptied_at = now() WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .unwrap_err();
    assert!(refused.to_string().contains("append-only"));
}
