// SPDX-License-Identifier: LicenseRef-Proprietary
//! Correcting a recorded number during setup: the replaced one leaves only its mask in history, a
//! number another person holds now is refused, a number only history names is free, nobody
//! corrects their own, and after go-live it is not corrected here. The numbers are synthetic.
use super::*;

/// Two more synthetic numbers, failing the check digit as every fixture number does (a valid one
/// may be a real person's); the server does not ask it of a Korean national's number.
const SECOND: &str = "9202022345674";
const THIRD: &str = "8503151234567";

async fn send(pool: &PgPool, f: &mut Fixture, id: Uuid, rrn: &str, extra: Value) -> Value {
    let mut b = body(pool, f, id).await;
    b["rrn"] = json!(rrn);
    for (key, value) in extra.as_object().into_iter().flatten() {
        b[key] = value.clone();
    }
    b
}

async fn setup(pool: &PgPool, f: &Fixture) {
    phase(pool, f, "SETUP").await;
}

async fn phase(pool: &PgPool, f: &Fixture, phase: &str) {
    sqlx::query("INSERT INTO tenant_phase(org_id,phase) VALUES($1,$2) ON CONFLICT(org_id) DO UPDATE SET phase=$2")
        .bind(f.principal.org_id.as_uuid())
        .bind(phase)
        .execute(pool)
        .await
        .unwrap();
}

async fn hmac(pool: &PgPool, id: Uuid) -> Vec<u8> {
    sqlx::query_scalar("SELECT rrn_hmac FROM employee_rrn WHERE employee_id=$1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn in_setup_a_number_is_corrected_and_the_old_one_keeps_only_its_mask(pool: PgPool) {
    let mut f = fixture(&pool).await;
    setup(&pool, &f).await;
    let [id, other] = f.ids;
    let first = body(&pool, &mut f, id).await;
    assert_eq!(put(app(&f, true), id, first).await.0, StatusCode::CREATED);
    let theirs = send(&pool, &mut f, other, SECOND, json!({})).await;
    assert_eq!(
        put(app(&f, true), other, theirs).await.0,
        StatusCode::CREATED
    );
    let status = f.hr.rrn_status(f.principal.clone(), id).await.unwrap();
    assert_eq!(serde_json::to_value(status).unwrap()["can_correct"], true);
    let old = hmac(&pool, id).await;

    let taken = send(&pool, &mut f, id, SECOND, json!({"correct": true})).await;
    refusal(app(&f, true), id, taken, 409, "rrn_in_use").await;
    let same = send(&pool, &mut f, id, "9001011234567", json!({"correct": true})).await;
    refusal(app(&f, true), id, same, 422, "rrn_unchanged").await;
    let fixed = send(&pool, &mut f, id, THIRD, json!({"correct": true})).await;
    let (status, value) = put(app(&f, true), id, fixed).await;
    assert_eq!(status, StatusCode::CREATED, "{value}");
    assert_eq!(value["recorded"], true);
    assert_ne!(hmac(&pool, id).await, old);

    let history: Vec<(String, String, Uuid)> = sqlx::query_as(
        "SELECT masked, reason_code, replaced_by FROM employee_rrn_history WHERE employee_id=$1",
    )
    .bind(id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        history,
        [(
            "900101-1******".to_owned(),
            "SETUP_ENTRY".to_owned(),
            *f.principal.user_id.as_uuid()
        )]
    );
    // Nothing that could recover the replaced number is kept, not even a blind index.
    let indexes: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.columns WHERE table_name='employee_rrn_history' \
          AND (column_name LIKE '%hmac%' OR column_name LIKE '%blind%')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(indexes, 0);
    // The number only history names now is free for the person it belongs to.
    let freed = send(
        &pool,
        &mut f,
        other,
        "9001011234567",
        json!({"correct": true}),
    )
    .await;
    assert_eq!(
        put(app(&f, true), other, freed).await.0,
        StatusCode::CREATED
    );
    let audit: Value = sqlx::query_scalar(
        "SELECT after_snap FROM audit_events WHERE target_id=$1 AND action='employee.rrn_record' \
          ORDER BY occurred_at DESC LIMIT 1",
    )
    .bind(id.to_string())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!audit.to_string().contains("234567") && !audit.to_string().contains("123456"));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_a_number_is_not_corrected_here(pool: PgPool) {
    let mut f = fixture(&pool).await;
    phase(&pool, &f, "OPERATING").await;
    let id = f.ids[0];
    let first = body(&pool, &mut f, id).await;
    let (status, recorded) = put(app(&f, true), id, first).await;
    assert_eq!(
        (status, &recorded["can_correct"]),
        (StatusCode::CREATED, &json!(false))
    );
    let status = f.hr.rrn_status(f.principal.clone(), id).await.unwrap();
    assert_eq!(serde_json::to_value(status).unwrap()["can_correct"], false);
    let reasoned = json!({"correct": true, "reason_code": "INPUT_ERROR"});
    let fixed = send(&pool, &mut f, id, THIRD, reasoned).await;
    refusal(app(&f, true), id, fixed, 409, "rrn_correction_setup_only").await;
    assert_ne!(hmac(&pool, id).await, Vec::<u8>::new());
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_correction_takes_only_a_listed_reason_and_no_number_in_its_note(pool: PgPool) {
    let mut f = fixture(&pool).await;
    setup(&pool, &f).await;
    let id = f.ids[0];
    let first = body(&pool, &mut f, id).await;
    assert_eq!(put(app(&f, true), id, first).await.0, StatusCode::CREATED);
    let made_up = send(
        &pool,
        &mut f,
        id,
        THIRD,
        json!({"correct": true, "reason_code": "WHATEVER"}),
    )
    .await;
    refusal(app(&f, true), id, made_up, 422, "reason_code_invalid").await;
    let leaked =
        json!({"correct": true, "reason_code": "INPUT_ERROR", "note": "was 900101-1234567"});
    let leaked = send(&pool, &mut f, id, THIRD, leaked).await;
    refusal(app(&f, true), id, leaked, 422, "note_holds_rrn").await;
    let listed = json!({"correct": true, "reason_code": "INPUT_ERROR", "note": "digits swapped"});
    let listed = send(&pool, &mut f, id, THIRD, listed).await;
    assert_eq!(put(app(&f, true), id, listed).await.0, StatusCode::CREATED);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_correction_needs_a_number_on_record(pool: PgPool) {
    let mut f = fixture(&pool).await;
    setup(&pool, &f).await;
    let id = f.ids[0];
    let fixed = send(&pool, &mut f, id, THIRD, json!({"correct": true})).await;
    refusal(app(&f, true), id, fixed, 409, "rrn_not_recorded").await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn nobody_corrects_their_own_number(pool: PgPool) {
    let mut f = fixture(&pool).await;
    setup(&pool, &f).await;
    let id = f.ids[0];
    let first = body(&pool, &mut f, id).await;
    assert_eq!(put(app(&f, true), id, first).await.0, StatusCode::CREATED);
    // Another account manages the directory, so the operator linked to the record is not its
    // sole holder (a sole operator's own correction is the logged break-glass pass).
    let org = *f.principal.org_id.as_uuid();
    let other = console_platform_test_support::seed_active_user(&pool, org, "MEMBER", "hr").await;
    let ops = *f.principal.user_id.as_uuid();
    sqlx::query(
        "WITH r AS (INSERT INTO access_roles (org_id, name_ko, status, version, created_by) \
           VALUES ($1, 'Directory', 'ACTIVE', 1, $3) RETURNING id), \
         v AS (INSERT INTO access_role_versions (org_id, role_id, version, name_ko, status, change_mode, created_by) \
           SELECT $1, id, 1, 'Directory', 'ACTIVE', 'SETUP', $3 FROM r), \
         l AS (INSERT INTO access_role_lines (org_id, role_id, version, domain, levels) \
           SELECT $1, id, 1, 'hr_basic', ARRAY['view', 'edit'] FROM r) \
         INSERT INTO access_grants (org_id, account_id, role_id, scope_kind, valid_from, effective_in_setup, change_mode, reason_code, granted_by) \
           SELECT $1, $2, id, 'TENANT', now() - interval '1 day', true, 'SETUP', 'NEW_HIRE', $3 FROM r",
    )
    .bind(org)
    .bind(other.as_uuid())
    .bind(ops)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE users SET employee_id=$2 WHERE id=$1")
        .bind(ops)
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    let fixed = send(&pool, &mut f, id, THIRD, json!({"correct": true})).await;
    let (status, value) = put(app(&f, true), id, fixed).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{value}");
    assert_eq!(value["error"]["code"], "own_record_forbidden");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_voided_persons_replaced_number_goes_with_their_personal_data(pool: PgPool) {
    let mut f = fixture(&pool).await;
    setup(&pool, &f).await;
    let id = f.ids[0];
    let first = body(&pool, &mut f, id).await;
    put(app(&f, true), id, first).await;
    let fixed = send(&pool, &mut f, id, THIRD, json!({"correct": true})).await;
    assert_eq!(put(app(&f, true), id, fixed).await.0, StatusCode::CREATED);
    // The setup delete, as the runtime role, destroys the person's personal data with the void.
    let at: time::OffsetDateTime =
        sqlx::query_scalar("SELECT updated_at FROM employees WHERE id=$1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let delete = serde_json::from_value(json!({
        "expected_updated_at": at.format(&time::format_description::well_known::Rfc3339).unwrap()
    }))
    .unwrap();
    f.hr.setup_delete_employee(f.principal.clone(), id, delete)
        .await
        .unwrap();
    let sealed: i64 = sqlx::query_scalar("SELECT count(*) FROM employee_rrn WHERE employee_id=$1")
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sealed, 0);
    let left: i64 =
        sqlx::query_scalar("SELECT count(*) FROM employee_rrn_history WHERE employee_id=$1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(left, 0);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_correction_keeps_a_domestic_residence_holders_identity_type(pool: PgPool) {
    let mut f = fixture(&pool).await;
    setup(&pool, &f).await;
    let id = f.ids[0];
    let first = send(
        &pool,
        &mut f,
        id,
        "9001016000017",
        json!({"id_type": "DOMESTIC_RESIDENCE"}),
    )
    .await;
    assert_eq!(put(app(&f, true), id, first).await.0, StatusCode::CREATED);
    let fixed = send(&pool, &mut f, id, "8503155123450", json!({"correct": true})).await;
    assert_eq!(put(app(&f, true), id, fixed).await.0, StatusCode::CREATED);
    let kept: String = sqlx::query_scalar("SELECT id_type FROM employees WHERE id=$1")
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(kept, "DOMESTIC_RESIDENCE");
}

/// Two corrections of one person at once take the tenant's recording lock before the person's
/// row: they run one after the other, the second finds the number already corrected (no deadlock,
/// no 500), and the record carries one correction. The test holds the lock for at most about four
/// seconds, well inside the form's ten-second wait, so neither gives up as busy however slow the
/// runner; the second starts once the first is seen waiting, or once the first budget has passed.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn two_corrections_at_once_run_one_after_the_other(pool: PgPool) {
    let mut f = fixture(&pool).await;
    setup(&pool, &f).await;
    let id = f.ids[0];
    let first = body(&pool, &mut f, id).await;
    assert_eq!(put(app(&f, true), id, first).await.0, StatusCode::CREATED);
    let a = send(&pool, &mut f, id, THIRD, json!({"correct": true})).await;
    let b = send(&pool, &mut f, id, THIRD, json!({"correct": true})).await;
    let mut gate = pool.begin().await.unwrap();
    let key = format!("employee_rrn:{}", f.principal.org_id.as_uuid());
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(key)
        .execute(gate.as_mut())
        .await
        .unwrap();
    let waiting = "SELECT count(*) FROM pg_locks l JOIN pg_database d ON d.oid = l.database \
        WHERE d.datname = current_database() AND l.locktype = 'advisory' AND NOT l.granted";
    // Polls until `want` writers wait at the lock or the budget runs out; either way it returns.
    let until = |want: i64, budget: std::time::Duration| {
        let pool = pool.clone();
        async move {
            let end = std::time::Instant::now() + budget;
            while std::time::Instant::now() < end {
                let n: i64 = sqlx::query_scalar(waiting).fetch_one(&pool).await.unwrap();
                if n >= want {
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        }
    };
    let one = tokio::spawn(put(app(&f, true), id, a));
    until(1, std::time::Duration::from_millis(2500)).await;
    let two = tokio::spawn(put(app(&f, true), id, b));
    until(2, std::time::Duration::from_millis(1500)).await;
    gate.commit().await.unwrap();
    let (a, b) = (one.await.unwrap(), two.await.unwrap());
    let mut statuses = [a.0, b.0];
    statuses.sort();
    let both = (&a.1, &b.1);
    let expected = [StatusCode::CREATED, StatusCode::UNPROCESSABLE_ENTITY];
    assert_eq!(statuses, expected, "{both:?}");
    let corrections: i64 =
        sqlx::query_scalar("SELECT count(*) FROM employee_rrn_history WHERE employee_id=$1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(corrections, 1, "the record carries one correction");
}
