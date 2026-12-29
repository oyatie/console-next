// SPDX-License-Identifier: LicenseRef-Proprietary
//! A database reader cannot recover a request's secrets from what a command keeps: no plaintext, no
//! passkey assertion, and no unkeyed digest to search offline. Retries still match by content.
use super::test_support::{Fixture, body};
use console_platform_test_support::MIGRATOR;
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

const RRN: &str = "9001011234567";
const ACCOUNT: &str = "110123456789";
const ASSERTION: &str = "planted-assertion-signature";

fn planted(account: &str, ceremony: &str) -> Value {
    json!({
        "mode": "echo",
        "value": "v",
        "rrn": RRN,
        "account_number": account,
        "step_up": {"binding": {"ceremony_id": ceremony}, "assertion": {"signature": ASSERTION}},
        "items": [{"id": 1, "sole_holder_step_up": {"binding": {"ceremony_id": ceremony}, "assertion": {"signature": ASSERTION}}}],
    })
}

#[test]
fn passkey_envelopes_leave_the_fingerprint_at_any_depth_while_flags_stay() {
    assert_eq!(
        super::fingerprint(
            br#"{"items":[{"id":1,"step_up":{"assertion":"a"}}],"sole_holder_step_up":{"assertion":"a"}}"#
        ),
        super::fingerprint(br#"{"items":[{"id":1,"step_up":{"assertion":"b"}}]}"#)
    );
    assert_ne!(
        super::fingerprint(br#"{"requires_step_up":true}"#),
        super::fingerprint(br#"{"requires_step_up":false}"#)
    );
}

/// The released input: an empty query's length prefix, then the body without its top-level `step_up`.
fn released_input(body: &Value) -> Vec<u8> {
    let mut body = body.clone();
    body.as_object_mut().unwrap().remove("step_up");
    body.sort_all_objects();
    let mut input = 0usize.to_be_bytes().to_vec();
    input.extend(serde_json::to_vec(&body).unwrap());
    input
}

async fn sha256_hex(f: &Fixture, input: &[u8]) -> String {
    sqlx::query_scalar("SELECT encode(sha256($1),'hex')")
        .bind(input)
        .fetch_one(&f.owner)
        .await
        .unwrap()
}

/// Every public table but the fixture's own business write, each row read as text.
async fn tables_holding(f: &Fixture, needles: &[String]) -> Vec<String> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT c.relname::text FROM pg_class c JOIN pg_namespace n ON n.oid=c.relnamespace
         WHERE n.nspname='public' AND c.relkind IN ('r','p') AND c.relname<>'ledger_http_probe'",
    )
    .fetch_all(&f.owner)
    .await
    .unwrap();
    let mut hits = Vec::new();
    for table in tables {
        let query = format!(
            "SELECT EXISTS (SELECT 1 FROM public.{table} x, unnest($1::text[]) n WHERE strpos(x::text, n) > 0)"
        );
        let found: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(query))
            .bind(needles)
            .fetch_one(&f.owner)
            .await
            .unwrap();
        if found {
            hits.push(table);
        }
    }
    hits
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn planted_secrets_and_their_unkeyed_digest_reach_no_stored_column(pool: PgPool) {
    let f = Fixture::new(pool).await;
    let sent = planted(ACCOUNT, "first");
    let applied = f.send("planted-secret-key-0001", sent.clone()).await;
    assert_eq!(applied.status(), StatusCode::CREATED);
    let mut stripped = sent.clone();
    stripped["items"][0]
        .as_object_mut()
        .unwrap()
        .remove("sole_holder_step_up");
    let needles = vec![
        RRN.to_owned(),
        ACCOUNT.to_owned(),
        ASSERTION.to_owned(),
        sha256_hex(&f, &released_input(&sent)).await,
        sha256_hex(&f, &released_input(&stripped)).await,
    ];
    assert_eq!(tables_holding(&f, &needles).await, Vec::<String>::new());
    let replay = f.send("planted-secret-key-0001", sent).await;
    assert_eq!(replay.status(), StatusCode::OK);
    let replayed = body(replay).await;
    assert_eq!(replayed["value"], "v");
    for secret in ["rrn", "account_number", "step_up"] {
        assert!(replayed.get(secret).is_none(), "{secret} was replayed");
    }
}

/// The registration-number form's body: everything but the number is known to a database reader.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_registration_number_body_is_not_stored_as_its_unkeyed_digest(pool: PgPool) {
    let f = Fixture::new(pool).await;
    let sent = json!({"value":"v","id_type":"RRN","rrn":RRN,"step_up":{"assertion":{"signature":ASSERTION}}});
    let applied = f.send("rrn-form-body-key-0001", sent.clone()).await;
    assert_eq!(applied.status(), StatusCode::CREATED);
    let stored: String =
        sqlx::query_scalar("SELECT request_fingerprint FROM command_outcomes WHERE org_id=$1")
            .bind(f.principal.org_id.as_uuid())
            .fetch_one(&f.owner)
            .await
            .unwrap();
    assert_ne!(stored, sha256_hex(&f, &released_input(&sent)).await);
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_retry_with_a_fresh_passkey_replays_and_a_different_number_is_refused(pool: PgPool) {
    let f = Fixture::new(pool).await;
    let key = "retry-fresh-passkey-01";
    let first = f.send(key, planted(ACCOUNT, "first")).await;
    assert_eq!(first.status(), StatusCode::CREATED);
    let operation = first.headers()["operation-id"].clone();
    let retry = f.send(key, planted(ACCOUNT, "second")).await;
    assert_eq!(
        retry.status(),
        StatusCode::OK,
        "a new ceremony is proof, not input"
    );
    assert_eq!(retry.headers()["operation-id"], operation);
    f.refused(
        f.send(key, planted("110123456780", "third")).await,
        StatusCode::CONFLICT,
        "idempotency_key_reused",
        1,
        1,
    )
    .await;
}

/// Two account numbers that share their last four digits are different requests: the whole number is
/// bound by the keyed fingerprint, wherever the body nests it, and no stored column holds either.
#[sqlx::test(migrator = "MIGRATOR")]
async fn an_account_number_is_bound_whole_and_stored_nowhere(pool: PgPool) {
    let f = Fixture::new(pool).await;
    let key = "whole-account-number-1";
    let entry = |number: &str, ceremony: &str| {
        json!({
            "mode": "echo",
            "value": "v",
            "bank_account": {"bank_code": "088", "account_number": number, "step_up": {"ceremony_id": ceremony}},
        })
    };
    let first = f.send(key, entry(ACCOUNT, "first")).await;
    assert_eq!(first.status(), StatusCode::CREATED);
    let retry = f.send(key, entry(ACCOUNT, "second")).await;
    assert_eq!(retry.status(), StatusCode::OK);
    assert_eq!(
        body(retry).await["bank_account"],
        json!({"bank_code": "088"})
    );
    let same_last_four = "110999456789";
    f.refused(
        f.send(key, entry(same_last_four, "third")).await,
        StatusCode::CONFLICT,
        "idempotency_key_reused",
        1,
        1,
    )
    .await;
    let numbers = [ACCOUNT.to_owned(), same_last_four.to_owned()];
    assert_eq!(tables_holding(&f, &numbers).await, Vec::<String>::new());
}

/// Lets a test rewrite a settled row's identity, as only a migration could.
async fn immutable(f: &Fixture, on: bool) {
    let toggle = if on { "ENABLE" } else { "DISABLE" };
    let statement =
        format!("ALTER TABLE command_outcomes {toggle} TRIGGER trg_command_outcome_immutable");
    sqlx::raw_sql(sqlx::AssertSqlSafe(statement))
        .execute(&f.owner)
        .await
        .unwrap();
}

/// Writes the row an older binary would have: the unkeyed digest and no key version.
async fn as_released(f: &Fixture, key: &str, input: &[u8], age: &str) {
    let digest = sha256_hex(f, input).await;
    immutable(f, false).await;
    sqlx::query("UPDATE command_outcomes SET request_fingerprint=$2, request_fingerprint_key=NULL, created_at=now()-$3::interval WHERE idempotency_key=$1")
        .bind(key).bind(digest).bind(age).execute(&f.owner).await.unwrap();
    immutable(f, true).await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_released_unkeyed_row_replays_only_inside_its_window(pool: PgPool) {
    let f = Fixture::new(pool).await;
    let sent = json!({"value":"legacy"});
    for key in ["legacy-recent-key-0001", "legacy-expired-key-001"] {
        assert_eq!(
            f.send(key, sent.clone()).await.status(),
            StatusCode::CREATED
        );
    }
    as_released(
        &f,
        "legacy-recent-key-0001",
        &released_input(&sent),
        "1 minute",
    )
    .await;
    as_released(
        &f,
        "legacy-expired-key-001",
        &released_input(&sent),
        "2 days",
    )
    .await;
    let recent = f.send("legacy-recent-key-0001", sent.clone()).await;
    assert_eq!(recent.status(), StatusCode::OK);
    assert_eq!(body(recent).await["value"], "legacy");
    f.refused(
        f.send("legacy-expired-key-001", sent).await,
        StatusCode::CONFLICT,
        "idempotency_key_reused",
        2,
        1,
    )
    .await;
}

/// The release before hashed an account number by its last four digits, so a retry that crosses the
/// rollout cannot be matched by the whole number: it is refused, and nothing runs a second time.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_released_row_with_an_account_number_refuses_its_retry(pool: PgPool) {
    let f = Fixture::new(pool).await;
    let (key, mut sent) = ("released-account-key-1", planted(ACCOUNT, "first"));
    let first = f.send(key, sent.clone()).await;
    assert_eq!(first.status(), StatusCode::CREATED);
    let retry = sent.clone();
    sent["account_number"] = json!("6789");
    as_released(&f, key, &released_input(&sent), "1 minute").await;
    f.refused(
        f.send(key, retry).await,
        StatusCode::CONFLICT,
        "idempotency_key_reused",
        1,
        1,
    )
    .await;
}

/// Without the key nobody can say whether this is the retry or another request, so the answer is what
/// the key's command came to, never "reused" (which invites sending it again under a new key), and
/// neither its stored result nor a second run.
#[sqlx::test(migrator = "MIGRATOR")]
async fn a_fingerprint_under_a_key_this_server_lacks_answers_the_stored_state(pool: PgPool) {
    let f = Fixture::new(pool).await;
    let sent = json!({"mode":"echo","value":"retired"});
    let states = [
        ("unknown-version-applied", "APPLIED", "command_applied"),
        (
            "unknown-version-running",
            "PROCESSING",
            "command_processing",
        ),
        ("unknown-version-refused", "REFUSED", "command_settled"),
    ];
    for (key, _, _) in states {
        assert_eq!(
            f.send(key, sent.clone()).await.status(),
            StatusCode::CREATED
        );
    }
    immutable(&f, false).await;
    for (key, state, _) in states {
        sqlx::query("UPDATE command_outcomes SET request_fingerprint_key=99, state=$2, settled_at=CASE WHEN $2='PROCESSING' THEN NULL ELSE now() END WHERE idempotency_key=$1")
            .bind(key).bind(state).execute(&f.owner).await.unwrap();
    }
    immutable(&f, true).await;
    for (key, _, code) in states {
        let retry = f.send(key, sent.clone()).await;
        let answer = f.refused(retry, StatusCode::CONFLICT, code, 3, 1).await;
        assert!(!answer.to_string().contains("retired"), "{answer}");
    }
}
