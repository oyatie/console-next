// SPDX-License-Identifier: LicenseRef-Proprietary
//! One linked row in every company table, so a table added later is covered without being listed.
use super::due_erase::run_due;
use super::*;

/// What stays: the acts, the proof of the erasure, the shredded keys and the reserved domains.
const KEPT: [&str; 4] = [
    "audit_events",
    "erasure_ledger",
    "organization_domains",
    "tenant_encryption_keys",
];

/// Every uuid of a company is the same one, so each reference points at the company's own rows.
/// The checks of single tables go: what may be written there is not what this proves.
pub(super) const PREPARE: &str = r"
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
END $$;
-- An administrator of the group did everything in the company that an account of another company can do.
CREATE FUNCTION sign_company(p_org uuid, p_account uuid) RETURNS bigint LANGUAGE plpgsql AS $$
DECLARE c record; signed bigint := 0;
BEGIN
  FOR c IN
    SELECT f.conrelid::regclass AS name, a.attname FROM pg_constraint f
      JOIN pg_attribute a ON a.attrelid = f.conrelid AND a.attnum = f.conkey[1]
     WHERE f.contype = 'f' AND f.confrelid = 'users'::regclass AND cardinality(f.conkey) = 1 AND f.confdeltype <> 'c'
       AND f.conparentid = 0 AND f.conrelid IN (SELECT ('public.' || quote_ident(t))::regclass FROM unnest(platform_company_tables()) t)
       AND NOT EXISTS (SELECT 1 FROM pg_constraint pair WHERE pair.conrelid = f.conrelid AND pair.contype = 'f'
         AND pair.confrelid = f.confrelid AND cardinality(pair.conkey) = 2 AND a.attnum = ANY (pair.conkey))
  LOOP
    BEGIN
      EXECUTE format('UPDATE %s SET %I = $1 WHERE org_id = $2', c.name, c.attname) USING p_account, p_org;
      signed := signed + 1;
    EXCEPTION WHEN unique_violation THEN NULL; -- one row per account, and its own company has it
    END;
  END LOOP;
  RETURN signed;
END $$;";

pub(super) async fn admin_of(owner: &PgPool, org: Uuid) -> Uuid {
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
    let signed: i64 = sqlx::query_scalar("SELECT sign_company($1, $2)")
        .bind(staying)
        .bind(a)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert!(signed > 50, "{signed} columns");
    tx.commit().await.unwrap();
    // A day like a leaver's, until which the account opens their own papers.
    sqlx::query("UPDATE users SET former_until = now() + interval '30 days' WHERE id = $1")
        .bind(a)
        .execute(&owner)
        .await
        .unwrap();
    // What an administrator of the leaving company did in the other one stays on the other's record.
    sqlx::query("INSERT INTO audit_events (org_id, actor, action, target_type, target_id, trace_id, span_id, occurred_at)
                 VALUES ($1, $2, 'platform.group.context', 'organization', $1::text, repeat('a', 32), repeat('b', 16), now())")
        .bind(staying)
        .bind(a)
        .execute(&owner)
        .await
        .unwrap();
    let empty: Vec<_> = rows_of(&owner, leaving)
        .await
        .into_iter()
        .filter(|(table, count, _)| *count == 0 && table != "erasure_ledger")
        .collect();
    assert_eq!(empty, [], "every table holds a row before the erasure");
    let other = rows_of(&owner, staying).await;

    erase::due(&owner, leaving, *admin.as_uuid()).await;
    let erased = run_due(&h).await;
    let failure: Option<String> =
        sqlx::query_scalar("SELECT failure FROM tenant_erase_requests WHERE target_org_id=$1")
            .bind(leaving)
            .fetch_one(&owner)
            .await
            .unwrap();
    assert_eq!((erased, failure), (1, None));

    assert!(!org_exists(&owner, leaving).await);
    let left: Vec<_> = rows_of(&owner, leaving)
        .await
        .into_iter()
        .filter(|(table, count, _)| *count > 0 && !KEPT.contains(&table.as_str()))
        .collect();
    assert_eq!(left, [], "no row of the erased company is left");
    assert_eq!(rows_of(&owner, staying).await, other);

    // The account they name is still there, and nothing of the person is.
    let account: Value = sqlx::query_scalar(
        "SELECT to_jsonb(u) - 'created_at' - 'erased_at' || jsonb_build_object(
                'erased', erased_at IS NOT NULL AND audit_actor_erased(id),
                'state', (SELECT status FROM auth_security.account_state WHERE account_id = u.id),
                'credentials', (SELECT count(*) FROM auth_webauthn_credentials WHERE user_id = u.id))
           FROM users u WHERE id = $1",
    )
    .bind(a)
    .fetch_one(&owner)
    .await
    .unwrap();
    assert_eq!(
        account,
        serde_json::json!({
            "id": a, "org_id": OrgId::platform().to_string(), "display_name": "-", "phone": null, "roles": [], "team": null,
            "is_active": false, "is_org_lead": false, "is_tenant_ops": false, "employee_id": null, "person_id": null,
            "principal_kind": "VENDOR", "former_until": null, "erased": true, "state": "retired", "credentials": 0,
        })
    );

    // The other company leaves later, and what the emptied account did there is not one of our operators' acts.
    archive_org(&service, &token, staying).await;
    erase::due(&owner, staying, *admin.as_uuid()).await;
    assert_eq!(run_due(&h).await, 1);
    assert!(!org_exists(&owner, staying).await);
    let acts: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT actor FROM audit_events WHERE action = 'platform.tenant.operator_act'",
    )
    .fetch_all(&owner)
    .await
    .unwrap();
    assert_eq!(acts, [*admin.as_uuid()]);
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

/// Consistency checks between rows: they let a company go as a whole, as the first test shows.
const CONSISTENCY: [&str; 3] = [
    "attendance_exception_resolution_consistent()",
    "attendance_month_close_lock_consistent()",
    "guard_support_preservation()",
];

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn every_guard_against_a_delete_steps_aside_for_an_erasure(owner: PgPool) {
    let refusing: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT t.tgfoid::regprocedure::text FROM pg_trigger t JOIN pg_proc p ON p.oid = t.tgfoid
          WHERE NOT t.tgisinternal AND t.tgtype & 8 = 8 AND p.prosrc ~* 'raise\\s+exception'
            AND p.prosrc !~ 'tenant_erase_covers|app\\.(platform_force_remove_org|maintenance_force_remove)'
            AND t.tgrelid IN (SELECT ('public.' || quote_ident(name))::regclass FROM unnest(platform_company_tables()) name)
          ORDER BY 1",
    )
    .fetch_all(&owner)
    .await
    .unwrap();
    assert_eq!(refusing, CONSISTENCY);

    // The line reads OLD.org_id, whichever event fires the trigger.
    let (guards, misplaced): (i64, Vec<String>) = sqlx::query_as(
        "SELECT count(*), COALESCE(array_agg(t.tgrelid::regclass || ' ' || t.tgname) FILTER (
                WHERE t.tgtype & 1 = 0 OR NOT EXISTS (SELECT 1 FROM pg_attribute a
                  WHERE a.attrelid = t.tgrelid AND a.attname = 'org_id' AND NOT a.attisdropped)), '{}')
           FROM pg_trigger t JOIN pg_proc p ON p.oid = t.tgfoid
          WHERE NOT t.tgisinternal AND p.prosrc ~ 'tenant_erase_covers'",
    )
    .fetch_one(&owner)
    .await
    .unwrap();
    assert!(guards > 0);
    assert_eq!(misplaced, Vec::<String>::new());
}

const STORED_FILE_NAMES: &str =
    "(s3|object|storage|original|token|thumbnail|preview|file|blob|media)_key$|storage_object_id$";

/// The erasure lists the stored files it deletes by table; a table added later must join that list,
/// or its files stay in storage with nothing left that names them.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn every_column_that_names_a_stored_file_is_on_the_erasures_list(owner: PgPool) {
    let columns: Vec<(String, bool)> = sqlx::query_as(
        r"SELECT c.relname || '.' || a.attname, list.sql ~ ('\m' || a.attname || '\s+FROM\s+' || c.relname || '\M')
            FROM pg_class c JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped,
                 (SELECT substring(prosrc FROM 'WITH candidates AS(.*?)INSERT INTO tenant_erase_s3_outbox') AS sql
                    FROM pg_proc WHERE proname = 'platform_force_remove_organization_command') list
           WHERE c.relnamespace = 'public'::regnamespace AND c.relkind IN ('r', 'p') AND NOT c.relispartition
             AND a.attname ~ $1
             AND EXISTS (SELECT FROM pg_attribute o WHERE o.attrelid = c.oid AND o.attname = 'org_id' AND NOT o.attisdropped)
           ORDER BY 1",
    )
    .bind(STORED_FILE_NAMES)
    .fetch_all(&owner)
    .await
    .unwrap();
    assert!(columns.iter().filter(|(_, listed)| *listed).count() > 9);
    let missing: Vec<_> = columns
        .iter()
        .filter(|(_, listed)| !listed)
        .map(|(column, _)| column.as_str())
        .collect();
    // An original and its time stamp are deleted by the row of their upload, which has the same keys.
    assert_eq!(
        missing,
        [
            "docs_retained_originals.original_key",
            "docs_retained_originals.token_key",
            "tenant_erase_s3_outbox.object_key",
        ],
        "only columns named like {STORED_FILE_NAMES} are found; add any other file column to the erasure's list by hand"
    );
}
