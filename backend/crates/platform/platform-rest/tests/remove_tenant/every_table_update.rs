// SPDX-License-Identifier: LicenseRef-Proprietary
//! The guards an erasure passes also stand before every daily change of a table. One that reads a column the
//! table does not have refuses each of them.
use super::every_table_erase::{PREPARE, admin_of};
use super::*;

/// Each such guard alone, on a row that keeps its values: the other triggers of the table are switched off.
const TRY: &str = r"
CREATE FUNCTION try_guards(p_org uuid) RETURNS TABLE (guard text, relation text, refusal text, code text)
LANGUAGE plpgsql AS $$
DECLARE t record; changed bigint;
BEGIN
  FOR t IN SELECT g.tgname, g.tgrelid::regclass AS name, p.proname FROM pg_trigger g JOIN pg_proc p ON p.oid = g.tgfoid
    WHERE NOT g.tgisinternal AND g.tgparentid = 0 AND g.tgtype & 17 = 17 AND p.prosrc ~ 'tenant_erase_covers'
  LOOP
    guard := t.proname; relation := t.name::text; refusal := NULL; code := NULL;
    BEGIN
      EXECUTE format('ALTER TABLE %s DISABLE TRIGGER ALL', t.name);
      EXECUTE format('ALTER TABLE %s ENABLE TRIGGER %I', t.name, t.tgname);
      EXECUTE format('UPDATE %s SET org_id = org_id WHERE org_id = $1', t.name) USING p_org;
      GET DIAGNOSTICS changed = ROW_COUNT;
      IF changed = 0 THEN refusal := 'no row'; code := 'none'; END IF;
      RAISE EXCEPTION 'undo' USING ERRCODE = 'ZZ001';
    EXCEPTION WHEN SQLSTATE 'ZZ001' THEN NULL;
      WHEN OTHERS THEN refusal := SQLERRM; code := SQLSTATE;
    END;
    RETURN NEXT;
  END LOOP;
END $$;";

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn every_guard_an_erasure_passes_can_read_the_tables_it_stands_on(owner: PgPool) {
    let h = Harness::new(&owner).await;
    let admin = seed_platform_admin(&owner).await;
    let token = h.token(admin, OrgId::platform(), true).await;
    let org = onboard(&h.service(), &token, "daily").await;
    let account = admin_of(&owner, org).await;
    let mut tx = owner.begin().await.unwrap();
    sqlx::raw_sql(PREPARE).execute(&mut *tx).await.unwrap();
    sqlx::raw_sql(TRY).execute(&mut *tx).await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("SELECT fill_company($1, $2, 'a')")
        .bind(org)
        .bind(account)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("SET LOCAL session_replication_role = origin")
        .execute(&mut *tx)
        .await
        .unwrap();
    let tried: Vec<(String, String, Option<String>, Option<String>)> =
        sqlx::query_as("SELECT guard, relation, refusal, code FROM try_guards($1)")
            .bind(org)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    let (company, others): (Vec<_>, Vec<_>) = tried
        .into_iter()
        .partition(|(guard, ..)| guard == "enforce_org_id_immutable");
    assert!(company.len() > 200, "{} tables", company.len());
    let refused: Vec<_> = company.iter().filter(|t| t.2.is_some()).collect();
    assert!(refused.is_empty(), "{refused:#?}");
    // Many of the others refuse every change; none may stumble over a column or find no row to stand before.
    let stumbled: Vec<_> = others
        .iter()
        .filter(|(.., code)| matches!(code.as_deref(), Some("42703" | "none")))
        .map(|(guard, relation, ..)| format!("{guard} {relation}"))
        .collect();
    assert!(others.len() > 30, "{} tables", others.len());
    // That table refuses every change, whatever the guard reads.
    assert_eq!(
        stumbled,
        ["canonical_person_row_immutable employee_person_bindings"]
    );
}
