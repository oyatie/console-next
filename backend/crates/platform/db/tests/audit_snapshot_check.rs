// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::panic)]
//! The check on an audit row's setting versions reads them in one pass, and accepts and refuses exactly what the
//! pattern it replaced did, value by value: an older build goes on writing, and no kept row turns invalid.
use serde_json::{Value, json};
use sqlx::migrate::Migrator;
use sqlx::{AssertSqlSafe, PgPool};

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");
const REPLACED: &str = include_str!("../migrations/0333_audit_snapshot_versions_only.sql");

/// The two rules as SQL over a column `decision_snapshot`: the replaced one from its migration, today's from the table.
async fn rules(pool: &PgPool) -> (String, String) {
    let (_, old) = REPLACED.split_once("CHECK (").unwrap();
    let (old, _) = old.rsplit_once(") NOT VALID;").unwrap();
    let new: Vec<String> = sqlx::query_scalar(
        "SELECT pg_get_expr(conbin, conrelid) FROM pg_constraint \
         WHERE conrelid = 'audit_events'::regclass AND contype = 'c' \
           AND pg_get_expr(conbin, conrelid) LIKE '%decision_snapshot%'",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let [new] = &new[..] else {
        panic!("one rule for the snapshot, not {new:?}");
    };
    (format!("({old})"), format!("({new})"))
}

/// What each rule says of each snapshot; a check refuses only a plain false.
async fn verdicts(pool: &PgPool, snapshots: &[Option<Value>]) -> Vec<(bool, bool)> {
    let (old, new) = rules(pool).await;
    sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {old} IS NOT FALSE, {new} IS NOT FALSE \
         FROM unnest($1::jsonb[]) WITH ORDINALITY AS given(decision_snapshot, n) ORDER BY n"
    )))
    .bind(snapshots)
    .fetch_all(pool)
    .await
    .unwrap()
}

fn hash(letters: &str, length: usize) -> String {
    format!("sha256:{}", &letters.repeat(65)[..length])
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_snapshot_holds_versions_and_nothing_else(pool: PgPool) {
    let good = hash("0a9f", 64);
    let id = "0b9c7e52-1111-4aAa-8fFf-00112233AABB";
    let cases = [
        (None, true),
        (Some(json!({})), true),
        (Some(json!({"a": good, "b": id, "c": 0, "d": 7.5})), true),
        (Some(json!({"a": hash("0a9f", 63)})), false),
        (Some(json!({"a": hash("0a9f", 65)})), false),
        (Some(json!({"a": hash("0A9F", 64)})), false),
        (Some(json!({"a": hash("0a9g", 64)})), false),
        (Some(json!({"a": good.to_uppercase()})), false),
        (Some(json!({"a": format!("{good}\n")})), false),
        (Some(json!({"a": format!("\n{good}")})), false),
        (Some(json!({"a": format!("{id}\n")})), false),
        (Some(json!({"a": id.replace('-', "")})), false),
        (Some(json!({"a": ""})), false),
        (Some(json!({"a": good, "b": ""})), false),
        (Some(json!({"a": good, "b": ", "})), false),
        (Some(json!({"a": format!("{good}\", \"{good}")})), false),
        (Some(json!({"a": format!("{good}, {good}")})), false),
        (Some(json!({"a": null})), false),
        (Some(json!({"a": true})), false),
        (Some(json!({"a": -1})), false),
        (Some(json!({"a": {"b": good}})), false),
        // A list is looked into, one level deep, by both.
        (Some(json!({"a": [good, 1]})), true),
        (Some(json!({"a": [good, "x"]})), false),
        (Some(json!({"a": [[good]]})), false),
        (Some(json!({"a": []})), true),
        (Some(Value::Null), false),
        (Some(json!([good])), false),
        (Some(json!(good)), false),
    ];
    let snapshots: Vec<_> = cases.iter().map(|(snapshot, _)| snapshot.clone()).collect();
    let said = verdicts(&pool, &snapshots).await;
    for ((snapshot, accepted), said) in cases.iter().zip(said) {
        assert_eq!(said, (*accepted, *accepted), "{snapshot:?}");
    }
}

/// Every version with one character changed, left out or put in, at every place.
#[sqlx::test(migrator = "MIGRATOR")]
async fn one_wrong_character_anywhere_is_judged_as_before(pool: PgPool) {
    let good = hash("0a9f", 64);
    let bases = [good.clone(), "0b9c7e52-1111-4aAa-8fFf-00112233AABB".into()];
    let others = "09afAFgG:-s\"\\,[] \n\r\t\u{1}\u{7f}\u{e9}\u{ff10}\u{1f600}";
    let mut snapshots = Vec::new();
    for base in &bases {
        let base: Vec<char> = base.chars().collect();
        for at in 0..=base.len() {
            let mut changed = Vec::new();
            for other in others.chars() {
                changed.push([&base[..at], &[other], &base[at..]].concat());
                if at < base.len() {
                    changed.push([&base[..at], &[other], &base[at + 1..]].concat());
                }
            }
            if at < base.len() {
                changed.push([&base[..at], &base[at + 1..]].concat());
            }
            for text in changed {
                let text: String = text.into_iter().collect();
                snapshots.push(Some(json!({"a": good, "b": text, "c": good})));
                snapshots.push(Some(json!({"a": text})));
            }
        }
    }
    let said = verdicts(&pool, &snapshots).await;
    for (snapshot, (old, new)) in snapshots.iter().zip(&said) {
        assert_eq!(old, new, "{snapshot:?}");
    }
    let accepted = said.iter().filter(|(_, new)| *new).count();
    assert!(
        accepted > 100 && accepted < said.len() / 2,
        "{accepted} of {}",
        said.len()
    );
}

/// A row names about 160 versions; a pattern run once for each was most of what writing the row cost.
#[sqlx::test(migrator = "MIGRATOR")]
async fn the_pattern_runs_once_for_a_row(pool: PgPool) {
    let (old, new) = rules(&pool).await;
    assert!(
        old.contains("like_regex"),
        "a path filter's pattern runs for each value"
    );
    assert!(!new.contains("like_regex"), "{new}");
}

/// The install takes seconds however many rows are kept: a row nobody could have written, put there under a check
/// that lets everything pass, stops no migration that does not read it. New rows meet the new check from then on.
#[sqlx::test(migrations = false)]
async fn the_install_reads_no_kept_row(pool: PgPool) {
    let first = MIGRATOR
        .iter()
        .find(|m| m.description == "audit snapshot one pass check")
        .unwrap();
    let before = Migrator {
        migrations: (MIGRATOR.iter().filter(|m| m.version < first.version))
            .cloned()
            .collect(),
        ..Migrator::DEFAULT
    };
    before.run(&pool).await.unwrap();
    // What dropping the old check rests on: every row kept until now has passed it.
    let old = "audit_events_decision_snapshot_check";
    assert_eq!(checks(&pool).await, [(old.to_owned(), true)]);
    sqlx::raw_sql(AssertSqlSafe(format!(
        "ALTER TABLE audit_events DROP CONSTRAINT {old}, ADD CONSTRAINT {old} CHECK (true)"
    )))
    .execute(&pool)
    .await
    .unwrap();
    write_a_word(&pool).await.unwrap();

    MIGRATOR.run(&pool).await.unwrap();
    let new = "audit_events_decision_snapshot_versions_check";
    assert_eq!(checks(&pool).await, [(new.to_owned(), false)]);
    let refused = write_a_word(&pool).await.unwrap_err();
    assert_eq!(refused.as_database_error().unwrap().constraint(), Some(new));
}

/// An audit row whose snapshot names a word where a version belongs.
async fn write_a_word(pool: &PgPool) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::raw_sql(
        "SET LOCAL session_replication_role = replica; \
         INSERT INTO audit_events (action, target_type, target_id, trace_id, span_id, occurred_at, decision_snapshot) \
         VALUES ('settings.read', 'setting', 'any', repeat('0', 32), repeat('0', 16), now(), '{\"a\": \"word\"}')",
    )
    .execute(tx.as_mut())
    .await?;
    tx.commit().await
}

/// The table's checks on the snapshot by name, and whether every kept row is known to pass them.
async fn checks(pool: &PgPool) -> Vec<(String, bool)> {
    sqlx::query_as(
        "SELECT conname::text, convalidated FROM pg_constraint \
         WHERE conrelid = 'audit_events'::regclass AND conname LIKE '%decision_snapshot%' ORDER BY 1",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}
