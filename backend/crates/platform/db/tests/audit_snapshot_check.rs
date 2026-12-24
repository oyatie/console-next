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
    let new: Vec<(String, bool)> = sqlx::query_as(
        "SELECT pg_get_expr(conbin, conrelid), convalidated FROM pg_constraint \
         WHERE conrelid = 'audit_events'::regclass AND contype = 'c' \
           AND pg_get_expr(conbin, conrelid) LIKE '%decision_snapshot%'",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let [(new, true)] = &new[..] else {
        panic!("one checked rule for the snapshot, not {new:?}");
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

/// Reading the kept rows can be cut, by its time limit, by a lock or with its job. The check it was reading for
/// stays in force for new rows, the old one beside it, and the next start goes on from there.
#[sqlx::test(migrations = false)]
async fn a_cut_validation_is_taken_up_by_the_next_start(pool: PgPool) {
    let validation = MIGRATOR
        .iter()
        .find(|m| m.description == "audit snapshot one pass check valid")
        .unwrap();
    let until = |version| Migrator {
        migrations: (MIGRATOR.iter().filter(|m| m.version < version))
            .cloned()
            .collect(),
        // A start that fails keeps the lock on its connection, which a pool would hand to the next.
        locking: false,
        ..Migrator::DEFAULT
    };
    let release = until(i64::MAX);
    until(validation.version).run(&pool).await.unwrap();
    let both = [
        ("audit_events_decision_snapshot_check".to_owned(), true),
        (
            "audit_events_decision_snapshot_versions_check".to_owned(),
            false,
        ),
    ];
    assert_eq!(checks(&pool).await, both);

    let mut other = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE audit_events IN SHARE UPDATE EXCLUSIVE MODE")
        .execute(other.as_mut())
        .await
        .unwrap();
    release.run(&pool).await.unwrap_err();
    assert_eq!(checks(&pool).await, both);

    other.rollback().await.unwrap();
    release.run(&pool).await.unwrap();
    assert_eq!(checks(&pool).await, [(both[1].0.clone(), true)]);
}

/// The table's checks on the snapshot by name, and whether every kept row passed them.
async fn checks(pool: &PgPool) -> Vec<(String, bool)> {
    sqlx::query_as(
        "SELECT conname::text, convalidated FROM pg_constraint \
         WHERE conrelid = 'audit_events'::regclass AND conname LIKE '%decision_snapshot%' ORDER BY 1",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}
