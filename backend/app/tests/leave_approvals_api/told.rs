// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whose open pages hear that leave was filed, decided or withdrawn: those who may read the request now.
use crate::{support::role_pool, world::*};
use console_kernel_core::{AuditAction, AuditEvent, BranchScope, OrgId, TraceContext, UserId};
use console_platform_authz::Principal;
use console_platform_db::{DbError, with_audits};
use console_platform_realtime::{PgRealtimeHub, RealtimeConnection, RealtimeEvent, StreamFrom};
use http::StatusCode;
use sqlx::PgPool;
use std::{sync::Arc, time::Duration};
use time::OffsetDateTime;
use uuid::Uuid;

const HEAD: &str = "SELECT COALESCE(max(seq), 0) FROM resource_changes WHERE org_id = $1";
/// The account of the person of a name.
const ACCOUNT: &str = "SELECT u.id FROM users u JOIN employees e ON e.id = u.employee_id WHERE u.org_id = $1 AND e.name = $2";

/// One signed-in account's open page. Its session carries no role, so what it hears of leave comes from the
/// account's grants as they stand.
struct Page {
    who: &'static str,
    user: UserId,
    stream: RealtimeConnection,
}

impl Page {
    async fn open(hub: &Arc<PgRealtimeHub>, who: &'static str, user: UserId, from: i64) -> Self {
        let session = Principal::new(user, OrgId::one(), Default::default(), BranchScope::All);
        let from = StreamFrom {
            last_message_id: None,
            last_event_id: Some(from),
        };
        let stream = hub.connect_stream(session, from).await;
        Self { who, user, stream }
    }

    /// Whether the page heard of leave up to `last`, and nothing that names the request.
    async fn heard(&mut self, last: impl Fn(&RealtimeEvent) -> bool) -> bool {
        let mut heard = false;
        loop {
            let frame = tokio::time::timeout(Duration::from_secs(10), self.stream.recv())
                .await
                .unwrap_or_else(|_| panic!("{} still waits", self.who))
                .unwrap();
            if let RealtimeEvent::Change { data, .. } = &frame
                && data.resource_type.starts_with("leave")
            {
                assert_eq!(data.resource_type, "leave", "{}", self.who);
                assert_eq!(data.id, Some(self.user.to_string()), "{}", self.who);
                heard = true;
            }
            if last(&frame) {
                return heard;
            }
        }
    }
}

async fn id(w: &World, sql: &'static str, name: &str) -> Uuid {
    sqlx::query_scalar(sql)
        .bind(OrgId::one().as_uuid())
        .bind(name)
        .fetch_one(&w.owner)
        .await
        .unwrap()
}

fn replayed(frame: &RealtimeEvent) -> bool {
    matches!(frame, RealtimeEvent::Hello { .. })
}

fn of(frame: &RealtimeEvent, kind: &str) -> bool {
    matches!(frame, RealtimeEvent::Change { data, .. } if data.resource_type == kind)
}

async fn hub(w: &World, toggles: &str) -> Arc<PgRealtimeHub> {
    let pool = role_pool(&w.owner, "console_rt").await;
    console_app::realtime_hub(&pool, &config(&w.keys, toggles))
}

/// Who heard of leave since the last call: each of `readers`, whose hint may take a moment, and whoever else
/// did before a change that every session of the company hears of at once.
async fn told(w: &World, pages: &mut [Page], readers: &[&str]) -> Vec<&'static str> {
    let mut told = Vec::new();
    for page in &mut *pages {
        if readers.contains(&page.who) {
            page.heard(|frame| of(frame, "leave")).await;
            told.push(page.who);
        }
    }
    let end = AuditEvent::new(
        None,
        AuditAction::new("tenant.go_live").unwrap(),
        "tenant",
        OrgId::one().to_string(),
        TraceContext::generate(),
        OffsetDateTime::now_utc(),
    )
    .with_org(OrgId::one());
    with_audits::<_, _, DbError>(&w.owner, OrgId::one(), move |_| {
        Box::pin(async move { Ok(((), vec![end])) })
    })
    .await
    .unwrap();
    for page in pages {
        if page.heard(|frame| of(frame, "tenant_settings")).await && !told.contains(&page.who) {
            told.push(page.who);
        }
    }
    told
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn leave_is_told_to_the_applicant_and_those_who_may_decide_it_now(owner: PgPool) {
    let w = world(owner).await;
    place_units(&w.owner).await;
    let unit =
        "SELECT org_unit_id FROM org_unit_revisions WHERE org_id = $1 AND attributes->>'name' = $2";
    let (product, sales) = (id(&w, unit, "Product").await, id(&w, unit, "Sales").await);
    let product = w.unlinked_approver("product", &Scope::Unit(product)).await;
    let sales = w.unlinked_approver("sales", &Scope::Unit(sales)).await;
    let accounts = [
        (
            "requester",
            UserId::from_uuid(id(&w, ACCOUNT, "Requester").await),
        ),
        (
            "teammate",
            UserId::from_uuid(id(&w, ACCOUNT, "Teammate").await),
        ),
        ("lead", UserId::from_uuid(id(&w, ACCOUNT, "TeamLead").await)),
        ("product", product.0),
        ("sales", sales.0),
    ];
    let hub = hub(&w, RELEASED).await;
    let _listener = Arc::clone(&hub).start_postgres_listener().await.unwrap();
    let head: i64 = one(&w.owner, HEAD).await;
    let mut pages = Vec::new();
    for (who, user) in accounts {
        let mut page = Page::open(&hub, who, user, head).await;
        page.heard(replayed).await;
        pages.push(page);
    }
    let readers = ["requester", "lead", "product"];

    let asked = w
        .request(&w.requester, "2026-07-06", "2026-07-06", None)
        .await;
    assert_eq!(told(&w, &mut pages, &readers).await, readers, "filed");
    let seen = w.open(&w.lead, &asked).await;
    assert!(told(&w, &mut pages, &[]).await.is_empty(), "only read");
    let (status, body) = w.decide(&w.lead, &asked, &seen, "APPROVE", "").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(told(&w, &mut pages, &readers).await, readers, "approved");

    let asked = w
        .request(&w.requester, "2026-07-08", "2026-07-08", None)
        .await;
    told(&w, &mut pages, &readers).await;
    let withdraw = format!(
        "/api/v2/leave/requests/{}/withdraw",
        asked.trim_start_matches("leave:")
    );
    let (status, body) = w.call(&w.requester, "POST", &withdraw, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    assert_eq!(told(&w, &mut pages, &readers).await, readers, "withdrawn");

    // The person moves while every page stays open: the new unit's approver hears of them, the old one no more.
    set(
        &w.owner,
        "UPDATE employees SET org_unit_id = (SELECT org_unit_id FROM employees WHERE org_id = $1 AND name = 'OtherUnit') \
          WHERE org_id = $1 AND name = 'Requester'",
    )
    .await;
    w.request(&w.requester, "2026-07-09", "2026-07-09", None)
        .await;
    let readers = ["requester", "lead", "sales"];
    assert_eq!(told(&w, &mut pages, &readers).await, readers, "moved");

    // A page that comes back reads what it missed under the same rule.
    let mut missed = Vec::new();
    for (who, user) in accounts {
        if Page::open(&hub, who, user, head)
            .await
            .heard(replayed)
            .await
        {
            missed.push(who);
        }
    }
    assert_eq!(missed, readers, "replayed");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn until_leave_approval_is_released_nobody_is_asked_who_may_read_and_nobody_is_told(
    owner: PgPool,
) {
    let w = world(owner).await;
    let request = w
        .request(&w.requester, "2026-07-06", "2026-07-06", None)
        .await;
    let lead = UserId::from_uuid(id(&w, ACCOUNT, "TeamLead").await);
    for released in [false, true] {
        let hub = hub(&w, if released { RELEASED } else { "approvals" }).await;
        let _listener = Arc::clone(&hub).start_postgres_listener().await.unwrap();
        let head = one(&w.owner, HEAD).await;
        let mut pages = [Page::open(&hub, "lead", lead, head).await];
        assert_eq!(pages[0].heard(replayed).await, released, "replayed");
        // Whoever is asked who may read a request waits here for the requests.
        let mut held = w.owner.begin().await.unwrap();
        sqlx::query("LOCK TABLE leave_requests IN ACCESS EXCLUSIVE MODE")
            .execute(&mut *held)
            .await
            .unwrap();
        sqlx::query(
            "WITH changed AS (INSERT INTO resource_changes (org_id, audit_event_id, resource_type, resource_id) \
                 VALUES ($1, gen_random_uuid(), 'leave_request', $2) RETURNING org_id, tx_id) \
             SELECT pg_notify('resource_changed', json_build_object('org', org_id, 'tx', tx_id::text)::text) FROM changed",
        )
        .bind(OrgId::one().as_uuid())
        .bind(request.trim_start_matches("leave:"))
        .execute(&w.owner)
        .await
        .unwrap();
        let mut asked = false;
        for _ in 0..if released { 500 } else { 50 } {
            asked = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_locks WHERE NOT granted AND relation = 'leave_requests'::regclass \
                   AND database = (SELECT oid FROM pg_database WHERE datname = current_database()))")
                .fetch_one(&w.owner)
                .await
                .unwrap();
            if asked {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(asked, released);
        held.rollback().await.unwrap();
        let hears: &[&str] = if released { &["lead"] } else { &[] };
        assert_eq!(told(&w, &mut pages, hears).await, hears);
    }
}
