// SPDX-License-Identifier: LicenseRef-Proprietary
//! What the scheduled run does with due erasures, and who is told when one does not happen.
use super::*;

pub(crate) async fn run_due(h: &Harness) -> i64 {
    PlatformProvisioner::run_due_tenant_erases(&h.force_pool)
        .await
        .unwrap()
}

pub(super) async fn failure(h: &Harness, org: Uuid) -> Option<String> {
    let request = PlatformProvisioner::new(Duration::ZERO)
        .read_tenant_erase(&h.rt_pool, org, OffsetDateTime::now_utc())
        .await
        .unwrap()
        .request
        .unwrap();
    assert_eq!(request.failed_at.is_some(), request.failure.is_some());
    request.failure
}

/// The company's row in the list our staff see.
async fn listed(service: &Router, token: &str, org: Uuid) -> Value {
    let request = Request::builder()
        .uri(PLATFORM_ORGS_PATH)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    let response = service.clone().oneshot(request).await.unwrap();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let orgs: Value = serde_json::from_slice(&bytes).unwrap();
    let row = orgs
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == org.to_string());
    row.unwrap().clone()
}

/// Failed erasures from before this version are not carried out unannounced after the update.
#[sqlx::test(migrations = false)]
async fn an_erasure_due_before_the_update_waits_for_a_new_approval(owner: PgPool) {
    const THIS: i64 = 20261224060200000;
    let migrator = &console_platform_test_support::MIGRATOR;
    let before = migrator
        .iter()
        .map(|m| m.version)
        .filter(|v| *v < THIS)
        .max()
        .unwrap();
    migrator.run_to(before, &owner).await.unwrap();
    let h = Harness::new(&owner).await;
    let admin = seed_platform_admin(&owner).await;
    let token = h.token(admin, OrgId::platform(), true).await;
    let service = h.service();
    let [forgotten, later] = [Uuid::new_v4(), Uuid::new_v4()];
    for (org, slug) in [(forgotten, "forgotten"), (later, "later")] {
        sqlx::query(
            "INSERT INTO organizations (id, slug, name, status) VALUES ($1, $2, $2, 'ARCHIVED')",
        )
        .bind(org)
        .bind(slug)
        .execute(&owner)
        .await
        .unwrap();
    }
    erase::due(&owner, forgotten, *admin.as_uuid()).await;
    migrator.run(&owner).await.unwrap();

    assert_eq!(run_due(&h).await, 0);
    assert!(org_exists(&owner, forgotten).await);
    assert_eq!(
        failure(&h, forgotten).await.as_deref(),
        Some("approval_withdrawn")
    );
    let row = listed(&service, &token, forgotten).await;
    assert_eq!(row["erase_notice"], "RECONFIRM", "{row}");
    let record: (Value, Value) = sqlx::query_as(
        "SELECT before_snap, after_snap FROM audit_events WHERE action = 'platform.tenant.erase.approval_withdrawn'",
    )
    .fetch_one(&owner)
    .await
    .unwrap();
    assert_eq!(record.0["approved_by"], admin.to_string());
    assert_eq!(record.1["target_org_id"], forgotten.to_string());
    let alarms = PlatformProvisioner::overdue_tenant_erases(&h.rt_pool)
        .await
        .unwrap();
    assert!(
        alarms.is_empty(),
        "a request that waits for a person rings no alarm"
    );

    erase::due(&owner, later, *admin.as_uuid()).await;
    assert_eq!(run_due(&h).await, 1);
    assert!(!org_exists(&owner, later).await);
    assert!(org_exists(&owner, forgotten).await);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_failed_erasure_is_told_and_never_stops_the_next_company(owner: PgPool) {
    let h = Harness::new(&owner).await;
    let admin = seed_platform_admin(&owner).await;
    let token = h.token(admin, OrgId::platform(), true).await;
    let service = h.service();
    let held = onboard(&service, &token, "held").await;
    let next = onboard(&service, &token, "next").await;
    for org in [held, next] {
        archive_org(&service, &token, org).await;
        erase::due(&owner, org, *admin.as_uuid()).await;
    }
    // A table without a company that names a row the sweep deletes. An account would be kept and emptied.
    sqlx::query("CREATE TABLE later_module (region_id uuid REFERENCES regions(id))")
        .execute(&owner)
        .await
        .unwrap();
    sqlx::query(
        "WITH region AS (INSERT INTO regions (name, org_id) VALUES ('Region', $1) RETURNING id)
         INSERT INTO later_module SELECT id FROM region",
    )
    .bind(held)
    .execute(&owner)
    .await
    .unwrap();

    assert_eq!(run_due(&h).await, 0);
    let reason = "23503 later_module later_module_region_id_fkey";
    assert_eq!(failure(&h, held).await.as_deref(), Some(reason));
    assert_eq!(run_due(&h).await, 1);
    assert!(org_exists(&owner, held).await);
    assert!(!org_exists(&owner, next).await);
    assert_eq!(run_due(&h).await, 0, "a failed company waits an hour");

    let overdue = PlatformProvisioner::overdue_tenant_erases(&h.rt_pool)
        .await
        .unwrap();
    let told: Vec<_> = overdue
        .iter()
        .map(|erase| (erase.target_org_id, erase.failure.as_deref(), erase.fresh))
        .collect();
    assert_eq!(told, [(held, Some(reason), true)]);
    let row = listed(&service, &token, held).await;
    assert_eq!(row["erase_notice"], "OVERDUE");
    assert!(row["erase_notice_since"].is_string(), "{row}");

    // A deletion that takes too long is a failure like any other.
    sqlx::raw_sql(
        "DROP TABLE later_module;
         CREATE FUNCTION slow() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM pg_sleep(5); RETURN OLD; END $$;
         CREATE TRIGGER slow BEFORE DELETE ON users FOR EACH ROW EXECUTE FUNCTION slow();",
    )
    .execute(&owner)
    .await
    .unwrap();
    an_hour_later(&owner, held).await;
    let mut command = h.force_pool.acquire().await.unwrap();
    sqlx::query("SET statement_timeout = '3s'")
        .execute(&mut *command)
        .await
        .unwrap();
    let erased: i64 =
        sqlx::query_scalar("SELECT platform_run_tenant_erase(platform_claim_due_tenant_erase())")
            .fetch_one(&mut *command)
            .await
            .unwrap();
    sqlx::query("RESET statement_timeout")
        .execute(&mut *command)
        .await
        .unwrap();
    drop(command);
    assert_eq!(erased, 0);
    assert_eq!(failure(&h, held).await.as_deref(), Some("57014"));

    sqlx::query("DROP TRIGGER slow ON users")
        .execute(&owner)
        .await
        .unwrap();
    an_hour_later(&owner, held).await;
    assert_eq!(run_due(&h).await, 1);
    assert!(!org_exists(&owner, held).await);
}

pub(super) async fn an_hour_later(owner: &PgPool, org: Uuid) {
    sqlx::query("UPDATE tenant_erase_requests SET attempted_at = attempted_at - interval '1 hour' WHERE target_org_id = $1")
        .bind(org)
        .execute(owner)
        .await
        .unwrap();
}

/// A colleague's window stays open on the company while it is erased.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_window_left_open_learns_when_its_company_was_erased(owner: PgPool) {
    let h = Harness::new(&owner).await;
    let admin = seed_platform_admin(&owner).await;
    let token = h.token(admin, OrgId::platform(), true).await;
    let service = h.service();
    let org = onboard(&service, &token, "open-window").await;
    archive_org(&service, &token, org).await;
    due(&owner, org, *admin.as_uuid()).await;
    assert_eq!(run_due(&h).await, 1);

    let read = |path: String| {
        let (service, token) = (service.clone(), token.clone());
        async move {
            let request = Request::builder()
                .uri(path)
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap();
            let response = service.oneshot(request).await.unwrap();
            let status = response.status();
            let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            (status, serde_json::from_slice::<Value>(&bytes).unwrap())
        }
    };
    let (status, body) = read(format!("/api/platform/orgs/{org}/erase")).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["error"]["code"], "tenant_erased");
    let erased_at: OffsetDateTime =
        sqlx::query_scalar("SELECT erased_at FROM tenant_erase_requests WHERE target_org_id=$1")
            .bind(org)
            .fetch_one(&owner)
            .await
            .unwrap();
    let told = body["error"]["details"]["erased_at"].as_str().unwrap();
    assert_eq!(
        OffsetDateTime::parse(told, &time::format_description::well_known::Rfc3339).unwrap(),
        erased_at
    );
    // Its access record is kept for two years, everything else for three.
    let until = body["error"]["details"]["audit_rows_until"]
        .as_str()
        .unwrap();
    assert_eq!(until[..4], (erased_at.year() + 3).to_string());
    assert_eq!(until[4..19], told[4..19]);
    // What the same window asks beside it is no failure of ours either.
    let (status, body) = read(format!("/api/platform/orgs/{org}/ops-recovery")).await;
    assert!(!status.is_server_error(), "{body}");
    // A company that never was is simply not found.
    let (status, body) = read(format!("/api/platform/orgs/{}/erase", Uuid::new_v4())).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["error"]["code"], "not_found");
}
