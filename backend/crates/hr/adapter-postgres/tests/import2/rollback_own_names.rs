// SPDX-License-Identifier: LicenseRef-Proprietary
//! The undo names the people it leaves inside its transaction. A release that names nobody gets
//! what the function did before it knew names, and no name reaches the next command.
use super::rollback_home_branch::{stage, workplace};
use super::rollback_own::{applied_to, seen};
use super::*;
use crate::own_row::link;
use serde_json::Value;
use sqlx::{Connection, PgConnection};

const FORMER: &str = include_str!(
    "../../../../platform/db/migrations/20261023061209000_employee_import_rollback.sql"
);

/// The function as it was created, before a caller could name anybody.
fn former() -> String {
    let text = &FORMER[FORMER
        .find("CREATE FUNCTION import_api.remove_employee_import_effects")
        .unwrap()..];
    let text = &text[..text.find("END $$;").unwrap() + "END $$;".len()];
    text.replacen("CREATE", "CREATE OR REPLACE", 1)
}

/// What is left once the runtime role has called the function (or `function`, put in its place)
/// for a run. The transaction is rolled back, so every call starts from the same records.
async fn remaining(
    conn: &mut PgConnection,
    (org, run): (Uuid, Uuid),
    function: Option<String>,
    names: Option<Uuid>,
) -> Value {
    let mut tx = conn.begin().await.unwrap();
    let function = function.unwrap_or_default();
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "{function}
         SET LOCAL session_replication_role = replica;
         UPDATE data_import_runs SET status = 'ROLLED_BACK', rolled_back_by = created_by, \
           rolled_back_at = now(), rollback_reason_code = 'WRONG_FILE' WHERE id = '{run}';
         SET LOCAL session_replication_role = origin;
         SELECT set_config('app.current_org', '{org}', true);"
    )))
    .execute(tx.as_mut())
    .await
    .unwrap();
    if let Some(name) = names {
        sqlx::query("SELECT set_config('app.import_undo_left', $1::UUID[]::TEXT, true)")
            .bind(vec![name])
            .execute(tx.as_mut())
            .await
            .unwrap();
    }
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "SET LOCAL ROLE console_rt;
         SELECT import_api.remove_employee_import_effects('{org}', '{run}');
         RESET ROLE;"
    )))
    .execute(tx.as_mut())
    .await
    .unwrap();
    let left = sqlx::query_scalar(
        "SELECT jsonb_build_object( \
           'homes', (SELECT jsonb_agg(e.id ORDER BY e.id) FROM employees e \
                     WHERE e.org_id = $1 AND e.home_branch_id IS NOT NULL), \
           'people', (SELECT jsonb_agg(to_jsonb(e) - 'updated_at' ORDER BY e.id) FROM employees e WHERE e.org_id = $1), \
           'profiles', (SELECT jsonb_agg(to_jsonb(p) ORDER BY p.employee_id) FROM employee_employment_profiles p WHERE p.org_id = $1), \
           'facts', (SELECT jsonb_agg(to_jsonb(f) ORDER BY f.employee_id) FROM employee_register_facts f WHERE f.org_id = $1), \
           'numbers', (SELECT jsonb_agg(to_jsonb(r) ORDER BY r.employee_id) FROM employee_rrn r WHERE r.org_id = $1))",
    )
    .bind(org)
    .fetch_one(tx.as_mut())
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    left
}

/// How many homes, profiles, register facts and registration numbers are left.
fn counts(left: &Value) -> [usize; 4] {
    ["homes", "profiles", "facts", "numbers"].map(|of| left[of].as_array().map_or(0, Vec::len))
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_release_that_names_nobody_gets_what_it_got_before(pool: PgPool) {
    let i = importer(pool).await;
    workplace(&i, Some(i.f.branch)).await;
    let (run, digest) = stage(&i, 2, "Assistant").await;
    i.apply(run, &digest).await.unwrap();
    let named = seen(&i, run).await.rows[0].employee_id;

    let of = (i.org(), run);
    let mut conn = i.owner.acquire().await.unwrap();
    let kept = remaining(&mut conn, of, None, Some(named)).await;
    let now = remaining(&mut conn, of, None, None).await;
    let before = remaining(&mut conn, of, Some(former()), None).await;
    assert_eq!(counts(&kept), [1; 4]);
    assert_eq!(counts(&before), [0; 4]);
    assert_eq!(now, before);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_people_an_undo_leaves_are_forgotten_with_its_transaction(pool: PgPool) {
    let i = importer(pool).await;
    let (run, ids) = applied_to(&i, &[("U-1", "Own Person"), ("U-2", "Other Person")]).await;
    link(&i, ids[0]).await;
    let ask = command(&seen(&i, run).await.preview_digest);
    i.f.hr
        .rollback_import(i.f.principal.clone(), run, ask, None, SOLO)
        .await
        .unwrap();

    // Every connection of the service at once, so the one the undo used is among them.
    let mut all = Vec::new();
    for _ in 0..i.f.rt.options().get_max_connections() {
        all.push(i.f.rt.acquire().await.unwrap());
    }
    let mut used = false;
    for conn in &mut all {
        // A name set for a transaction reads as empty afterwards, one never set as missing.
        let names: Option<String> =
            sqlx::query_scalar("SELECT current_setting('app.import_undo_left', true)")
                .fetch_one(conn.as_mut())
                .await
                .unwrap();
        used |= names.is_some();
        assert_eq!(names.unwrap_or_default(), "");
    }
    assert!(used);
}
