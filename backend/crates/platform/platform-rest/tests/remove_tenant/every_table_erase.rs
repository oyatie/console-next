// SPDX-License-Identifier: LicenseRef-Proprietary
//! One linked row in every company table, so a table added later is covered without being listed.
use super::*;

/// What stays: the proof of the erasure, the shredded keys and the reserved domains.
const KEPT: [&str; 3] = [
    "erasure_ledger",
    "organization_domains",
    "tenant_encryption_keys",
];

/// Every uuid of a company is the same one, so each reference points at the company's own rows.
/// The checks of single tables go: what may be written there is not what this proves.
const PREPARE: &str = r"
DO $$ DECLARE c record; BEGIN
  FOR c IN SELECT conrelid::regclass AS name, string_agg(format('DROP CONSTRAINT %I', conname), ',') AS drops
    FROM pg_constraint WHERE contype = 'c' AND connamespace = 'public'::regnamespace AND conrelid <> 0 GROUP BY 1
  LOOP EXECUTE format('ALTER TABLE %s %s', c.name, c.drops); END LOOP;
END $$;
CREATE TABLE any_ping PARTITION OF location_pings DEFAULT;
CREATE FUNCTION fill_company(p_org uuid, p_one uuid, p_mark text) RETURNS void LANGUAGE plpgsql AS $$
DECLARE t record;
BEGIN
  FOR t IN
    SELECT c.oid::regclass AS name, string_agg(quote_ident(a.attname), ',') AS cols,
      string_agg(format('%L::%s', CASE
        WHEN a.attname = 'org_id' THEN p_org::text
        WHEN y.typname = 'uuid' THEN p_one::text
        WHEN y.typname IN ('json', 'jsonb') THEN '{}'
        WHEN y.typname = 'bytea' THEN '\x01'
        WHEN y.typname IN ('time', 'timetz') THEN '00:00'
        WHEN y.typcategory = 'E' THEN (SELECT enumlabel FROM pg_enum WHERE enumtypid = y.oid ORDER BY enumsortorder LIMIT 1)
        WHEN y.typcategory = 'S' THEN p_mark
        WHEN y.typcategory = 'B' THEN 'false'
        WHEN y.typcategory = 'D' THEN '2026-01-01'
        WHEN y.typcategory = 'T' THEN '1 day'
        WHEN y.typcategory = 'I' THEN '127.0.0.1'
        WHEN y.typcategory = 'A' THEN '{}'
        WHEN y.typcategory = 'R' THEN 'empty'
        ELSE '1'
      END, format_type(a.atttypid, a.atttypmod)), ',') AS vals
    FROM pg_class c JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped
      AND a.attgenerated = '' AND a.attidentity <> 'a' JOIN pg_type y ON y.oid = a.atttypid
    WHERE c.relnamespace = 'public'::regnamespace AND c.relkind IN ('r', 'p') AND NOT c.relispartition
      AND c.relname <> 'erasure_ledger'
      AND EXISTS (SELECT 1 FROM pg_attribute o WHERE o.attrelid = c.oid AND o.attname = 'org_id' AND NOT o.attisdropped)
    GROUP BY c.oid
  LOOP
    EXECUTE format('INSERT INTO %s (%s) VALUES (%s) ON CONFLICT DO NOTHING', t.name, t.cols, t.vals);
  END LOOP;
END $$;";

async fn admin_of(owner: &PgPool, org: Uuid) -> Uuid {
    sqlx::query_scalar("SELECT id FROM users WHERE org_id = $1")
        .bind(org)
        .fetch_one(owner)
        .await
        .unwrap()
}

/// Every company table with the number and a digest of the company's rows.
async fn rows_of(owner: &PgPool, org: Uuid) -> Vec<(String, i64, Option<String>)> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT c.relname::text FROM pg_class c JOIN pg_attribute a ON a.attrelid = c.oid AND a.attname = 'org_id' AND NOT a.attisdropped
         WHERE c.relnamespace = 'public'::regnamespace AND c.relkind IN ('r', 'p') AND NOT c.relispartition ORDER BY 1",
    )
    .fetch_all(owner)
    .await
    .unwrap();
    let mut held = Vec::new();
    for table in tables {
        let sql = format!(
            "SELECT count(*), md5(string_agg(t::text, '|' ORDER BY t::text)) FROM {table} t WHERE org_id = $1"
        );
        let (count, digest) = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(org)
            .fetch_one(owner)
            .await
            .unwrap();
        held.push((table, count, digest));
    }
    held
}

async fn run_due(h: &Harness) -> i64 {
    PlatformProvisioner::run_due_tenant_erases(&h.force_pool)
        .await
        .unwrap()
}

async fn failure(h: &Harness, org: Uuid) -> Option<String> {
    let request = PlatformProvisioner::new(Duration::ZERO)
        .read_tenant_erase(&h.rt_pool, org, OffsetDateTime::now_utc())
        .await
        .unwrap()
        .request
        .unwrap();
    assert_eq!(request.failed_at.is_some(), request.failure.is_some());
    request.failure
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_company_with_a_row_in_every_table_is_erased_and_no_other_company_changes(owner: PgPool) {
    let h = Harness::new(&owner).await;
    let admin = seed_platform_admin(&owner).await;
    let token = h.token(admin, OrgId::platform(), true).await;
    let service = h.service();
    let leaving = onboard(&service, &token, "leaving").await;
    let staying = onboard(&service, &token, "staying").await;
    archive_org(&service, &token, leaving).await;
    let (a, b) = (
        admin_of(&owner, leaving).await,
        admin_of(&owner, staying).await,
    );
    let mut tx = owner.begin().await.unwrap();
    sqlx::raw_sql(PREPARE).execute(&mut *tx).await.unwrap();
    // A made-up row meets no foreign key of another table before all of them are written.
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await
        .unwrap();
    for (org, one, mark) in [(leaving, a, "a"), (staying, b, "b")] {
        sqlx::query("SELECT fill_company($1, $2, $3)")
            .bind(org)
            .bind(one)
            .bind(mark)
            .execute(&mut *tx)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    let empty: Vec<_> = rows_of(&owner, leaving)
        .await
        .into_iter()
        .filter(|(table, count, _)| *count == 0 && table != "erasure_ledger")
        .collect();
    assert_eq!(empty, [], "every table holds a row before the erasure");
    let other = rows_of(&owner, staying).await;

    erase::due(&owner, leaving, *admin.as_uuid()).await;
    let erased = run_due(&h).await;
    assert_eq!((erased, failure(&h, leaving).await), (1, None));

    assert!(!org_exists(&owner, leaving).await);
    let left: Vec<_> = rows_of(&owner, leaving)
        .await
        .into_iter()
        .filter(|(table, count, _)| *count > 0 && !KEPT.contains(&table.as_str()))
        .collect();
    assert_eq!(left, [], "no row of the erased company is left");
    assert_eq!(rows_of(&owner, staying).await, other);
}

/// The sweep reaches tables with an org_id only, so nothing else may hold on to a company's rows.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn no_table_outside_a_company_can_stop_an_erasure(owner: PgPool) {
    let holding: Vec<String> = sqlx::query_scalar(
        "WITH company AS (SELECT attrelid AS id FROM pg_attribute WHERE attname = 'org_id' AND NOT attisdropped)
         SELECT f.conrelid::regclass || ' ' || f.conname FROM pg_constraint f JOIN company ON company.id = f.confrelid
         WHERE f.contype = 'f' AND f.confdeltype IN ('a', 'r') AND f.conparentid = 0
           AND f.connamespace = 'public'::regnamespace AND f.conrelid NOT IN (SELECT id FROM company)
         ORDER BY 1",
    )
    .fetch_all(&owner)
    .await
    .unwrap();
    // granted_by is never written.
    assert_eq!(
        holding,
        ["group_role_grants group_role_grants_granted_by_fkey"]
    );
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
    sqlx::query("CREATE TABLE later_module (user_id uuid REFERENCES users(id))")
        .execute(&owner)
        .await
        .unwrap();
    sqlx::query("INSERT INTO later_module VALUES ($1)")
        .bind(admin_of(&owner, held).await)
        .execute(&owner)
        .await
        .unwrap();

    assert_eq!(run_due(&h).await, 0);
    let reason = "23503 later_module later_module_user_id_fkey";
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
    let listed = Request::builder()
        .uri(PLATFORM_ORGS_PATH)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    let response = service.oneshot(listed).await.unwrap();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let orgs: Value = serde_json::from_slice(&bytes).unwrap();
    let row = orgs
        .as_array()
        .unwrap()
        .iter()
        .find(|org| org["id"] == held.to_string());
    assert!(row.unwrap()["erase_overdue_since"].is_string(), "{orgs}");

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
    let erased: i64 = sqlx::query_scalar("SELECT platform_run_due_tenant_erases()")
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
    sqlx::query("UPDATE tenant_erase_requests SET failed_at = failed_at - interval '1 hour' WHERE target_org_id = $1")
        .bind(org)
        .execute(owner)
        .await
        .unwrap();
}
