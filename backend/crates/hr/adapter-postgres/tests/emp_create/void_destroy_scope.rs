// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a void's destroy covers: every personal side record of the person, wherever it runs (a
//! setup delete at once, the retention purge later), and, for a setup delete only, the free text
//! kept work records hold about them. The photo objects go after the commit, through a retried
//! purge. A catalog guard keeps every table that names an employee and holds personal data either
//! handled or exempt with its reason. Synthetic data.

use std::collections::BTreeSet;
use std::sync::Mutex;

use sqlx::PgPool;
use uuid::Uuid;

use crate::fixture::{Fixture, fixture};
use crate::void::{delete_body, register, version};

/// One sentinel per handled column; the destroy must leave none of them.
const SENTINEL: &str = "ZZSENTINEL";

/// The text a destroyed value is replaced with (as the destroyed name reads).
const GONE: &str = "(\u{D30C}\u{AE30}\u{B428})";

const SEED: &str = r#"
SET LOCAL session_replication_role = replica;
INSERT INTO employee_addresses (org_id, id, employee_id, source, road_addr_part1, si_nm, detail, as_printed, created_by)
VALUES ('{O}', '{A}', '{E}', 'MANUAL_UNVERIFIED', 'ZZSENTINEL road', 'ZZSENTINEL si', 'ZZSENTINEL detail', 'ZZSENTINEL printed', '{U}');
INSERT INTO employee_emergency_contacts (org_id, employee_id, seq, name, relation, phone_e164, created_by)
VALUES ('{O}', '{E}', 1, 'ZZSENTINEL contact', 'OTHER', '+821012345678', '{U}');
INSERT INTO employee_careers (org_id, employee_id, seq, employer_name, from_month, duty, leave_reason, created_by)
VALUES ('{O}', '{E}', 1, 'ZZSENTINEL employer', '2020-01-01', 'ZZSENTINEL duty', 'ZZSENTINEL leave', '{U}');
INSERT INTO employee_residence_statuses (org_id, employee_id, code, valid_from) VALUES ('{O}', '{E}', 'F-4', '2020-01-01');
INSERT INTO employee_photo_uploads (org_id, id, employee_id, object_key, content_type, byte_size, issued_by, confirmed_at)
VALUES ('{O}', '{P1}', '{E}', '{O}/hr/employee-photos/{E}/{P1}', 'image/jpeg', 10, '{U}', now()),
       ('{O}', '{P2}', '{E}', '{O}/hr/employee-photos/{E}/{P2}', 'image/png', 10, '{U}', NULL);
INSERT INTO employee_personal_facts (org_id, employee_id, name_hanja, name_en, nationality, personal_email, photo_upload_id)
VALUES ('{O}', '{E}', 'ZZSENTINEL hanja', 'ZZSENTINEL en', 'KR', 'zzsentinel@example.com', '{P1}')
ON CONFLICT (org_id, employee_id) DO UPDATE SET name_hanja = EXCLUDED.name_hanja, name_en = EXCLUDED.name_en,
  nationality = EXCLUDED.nationality, personal_email = EXCLUDED.personal_email, photo_upload_id = EXCLUDED.photo_upload_id;
INSERT INTO employee_register_facts (org_id, employee_id, sex, address_id, register_note)
VALUES ('{O}', '{E}', 'FEMALE', '{A}', 'ZZSENTINEL register')
ON CONFLICT (org_id, employee_id) DO UPDATE SET sex = EXCLUDED.sex, address_id = EXCLUDED.address_id, register_note = EXCLUDED.register_note;
INSERT INTO employee_bank_account_attestations (org_id, employee_id, old_value, new_value, reason_code, note, attested_by)
VALUES ('{O}', '{E}', false, true, 'SETUP_ENTRY', 'ZZSENTINEL bank note', '{U}');
INSERT INTO employee_bank_accounts (org_id, employee_id, bank_code, bank_name, account_last4, holder_name, ciphertext,
  nonce, dek_wrapped, dek_nonce, key_version, alg_id, kek_id, msg_id, commitment_tag, source, recorded_by)
VALUES ('{O}', '{E}', '088', 'ZZSENTINEL bank', '6789', 'ZZSENTINEL holder', decode(repeat('ab', 32), 'hex'),
  decode(repeat('01', 12), 'hex'), decode(repeat('02', 40), 'hex'), ''::bytea, 3, 'aws-esdk-v2-aes256-gcm-hkdf-sha256-kwp',
  'test-kek', decode(repeat('03', 32), 'hex'), decode(repeat('04', 32), 'hex'), 'HR', '{U}');
INSERT INTO employee_bank_account_history (org_id, employee_id, bank_code, bank_name, account_last4, source, recorded_by,
  recorded_at, replaced_by)
VALUES ('{O}', '{E}', '004', 'ZZSENTINEL old bank', '1234', 'HR', '{U}', now(), '{U}');
INSERT INTO roster_field_values (org_id, employee_id, field_id, value_text, updated_by)
VALUES ('{O}', '{E}', gen_random_uuid(), 'ZZSENTINEL roster', '{U}');
INSERT INTO import_run_row_snapshots (org_id, run_id, employee_id, source_key, outcome, before)
VALUES ('{O}', gen_random_uuid(), '{E}', 'sheet!2', 'UPDATED', '{"job": "ZZSENTINEL job"}');
INSERT INTO hr_certificates (org_id, employee_id, certificate_year, seq, certificate_no, kind, items, purpose, snapshot, issued_by)
VALUES ('{O}', '{E}', 2026, 1, '2026-0001', 'EMPLOYMENT', '{period}', 'ZZSENTINEL purpose', '{"name": "ZZSENTINEL cert"}', '{U}');
UPDATE employee_lifecycle_events SET comment = 'ZZSENTINEL comment' WHERE org_id = '{O}' AND employee_id = '{E}';
INSERT INTO change_set_lines (org_id, change_set_id, employee_id, expected_head_version, effective_date, comment)
VALUES ('{O}', gen_random_uuid(), '{E}', 1, '2026-09-01', 'ZZSENTINEL line');
INSERT INTO employee_corrections (org_id, employee_id, field, new_value, reason_code, note, corrected_by)
VALUES ('{O}', '{E}', 'job', '"x"', 'SETUP_ENTRY', 'ZZSENTINEL correction', '{U}');
INSERT INTO employee_number_changes (org_id, employee_id, to_number, effective_date, reason_code, note, changed_by)
VALUES ('{O}', '{E}', 'N-9', '2026-09-01', 'SETUP_ENTRY', 'ZZSENTINEL number', '{U}');
INSERT INTO org_unit_head_appointments (org_id, target_kind, target_id, employee_id, head_role, valid_from, note)
VALUES ('{O}', 'ORG_UNIT', gen_random_uuid(), '{E}', 'PRIMARY', '2026-09-01', 'ZZSENTINEL head');
INSERT INTO employee_exit_cases (org_id, employee_id, effective_exit_date, site_manager_note, reported_by, closed_reason)
VALUES ('{O}', '{E}', '2026-12-31', 'ZZSENTINEL site note', '{U}', 'ZZSENTINEL closed');
INSERT INTO attendance_entries (org_id, batch_id, employee_id, work_date, kind, created_by, reason)
VALUES ('{O}', gen_random_uuid(), '{E}', '2026-09-02', 'ABSENT', '{U}', 'ZZSENTINEL attendance');
INSERT INTO attendance_entries (org_id, batch_id, employee_id, work_date, kind, created_by, reason, supersedes_id)
VALUES ('{O}', gen_random_uuid(), '{E}', '2026-09-03', 'VOID', '{U}', 'ZZSENTINEL void', gen_random_uuid());
INSERT INTO attendance_schedule_layers (org_id, scope_kind, employee_id, pattern_id, effective_from, reason, evidence_ref,
  version, status, cancel_reason, cancelled_by, cancelled_at, created_by, idempotency_key, request_fingerprint)
VALUES ('{O}', 'PERSON', '{E}', gen_random_uuid(), '2026-10-01', 'TEMPORARY', 'ZZSENTINEL layer evidence',
  1, 'CANCELLED', 'ZZSENTINEL layer cancel', '{U}', now(), '{U}', 'idempotency-key-0002', repeat('b', 64));
INSERT INTO attendance_overtime_approvals (org_id, employee_id, work_date, from_minutes, to_minutes, approver_employee_id,
  method_code, evidence, recorded_by, decision_kind, decision_reason, idempotency_key, request_fingerprint, non_work)
VALUES ('{O}', '{E}', '2026-09-02', 1080, 1140, '{E}', 'WRITTEN', '[]', '{U}', 'NOT_WORK', 'ZZSENTINEL decision',
  'idempotency-key-0003', repeat('c', 64), jsonb_build_object('entry_id', gen_random_uuid(), 'reason_code', 'OTHER',
  'evidence_ref', 'ZZSENTINEL non-work evidence', 'written_notice_on', '2026-09-02'));
INSERT INTO attendance_declared_overtime_approvals (org_id, employee_id, work_date, entry_id, minutes, approver_employee_id, reason, recorded_by, idempotency_key, request_fingerprint)
VALUES ('{O}', '{E}', '2026-09-02', gen_random_uuid(), 30, '{E}', 'ZZSENTINEL declared', '{U}', 'idempotency-key-0001', repeat('a', 64));
INSERT INTO payroll_run_exceptions (org_id, run_id, employee_id, employee_display_name, kind, severity, summary_ko, status, resolved_reason, resolved_by, resolved_at)
VALUES ('{O}', gen_random_uuid(), '{E}', 'Synthetic Person', 'PRORATION', 'warn', '-', 'HELD', 'ZZSENTINEL held', '{U}', now());
"#;

struct Seeded {
    employee: Uuid,
    uploads: [Uuid; 2],
}

/// Registers a person and writes a sentinel into every column the destroy handles (owner-side,
/// triggers off, as a later migration or an older writer could have left them).
async fn seeded(pool: &PgPool, f: &Fixture, key: &str) -> Seeded {
    let employee = register(f, key, "2026-09-01", "").await;
    let uploads = [Uuid::new_v4(), Uuid::new_v4()];
    let sql = SEED
        .replace("{O}", &f.principal.org_id.as_uuid().to_string())
        .replace("{E}", &employee.to_string())
        .replace("{U}", &f.principal.user_id.as_uuid().to_string())
        .replace("{A}", &Uuid::new_v4().to_string())
        .replace("{P1}", &uploads[0].to_string())
        .replace("{P2}", &uploads[1].to_string());
    let mut tx = pool.begin().await.unwrap();
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
        .execute(tx.as_mut())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    Seeded { employee, uploads }
}

/// Every table with an `employee_id` column, and the rows of `employee` there that still carry
/// the sentinel, as `table: row`.
async fn sentinels(pool: &PgPool, employee: Uuid) -> Vec<String> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT c.table_name::text FROM information_schema.columns c \
           JOIN information_schema.tables t ON t.table_schema = c.table_schema AND t.table_name = c.table_name \
          WHERE c.table_schema = 'public' AND c.column_name = 'employee_id' AND t.table_type = 'BASE TABLE' \
          ORDER BY 1",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let mut found = Vec::new();
    for table in tables {
        let rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT to_jsonb(t)::text FROM {table} t WHERE t.employee_id = $1 AND to_jsonb(t)::text LIKE $2"
        )))
        .bind(employee)
        .bind(format!("%{SENTINEL}%"))
        .fetch_all(pool)
        .await
        .unwrap();
        found.extend(rows.into_iter().map(|row| format!("{table}: {row}")));
    }
    found
}

async fn count(pool: &PgPool, sql: &str, employee: Uuid) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
        .bind(employee)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_setup_delete_destroys_every_personal_side_record_and_the_free_text_of_work_records(
    pool: PgPool,
) {
    let f = fixture(pool.clone()).await;
    let s = seeded(&pool, &f, "scope-setup").await;
    assert!(!sentinels(&pool, s.employee).await.is_empty(), "seeded");
    f.hr.setup_delete_employee(
        f.principal.clone(),
        s.employee,
        delete_body(version(&pool, s.employee).await, false),
    )
    .await
    .unwrap();
    assert_eq!(sentinels(&pool, s.employee).await, Vec::<String>::new());
    // The person's own side records went whole.
    for table in [
        "employee_addresses",
        "employee_emergency_contacts",
        "employee_careers",
        "employee_residence_statuses",
        "roster_field_values",
    ] {
        let sql = format!("SELECT count(*) FROM {table} WHERE employee_id = $1");
        assert_eq!(count(&pool, &sql, s.employee).await, 0, "{table}");
    }
    // Kept work records keep their dates and codes, with the text replaced.
    let line: (String, Option<String>) = sqlx::query_as(
        "SELECT l.comment, (SELECT reason_code FROM employee_corrections c WHERE c.employee_id = l.employee_id) \
           FROM change_set_lines l WHERE l.employee_id = $1",
    )
    .bind(s.employee)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(line, (GONE.into(), Some("SETUP_ENTRY".into())));
    // Every photo upload of the person is queued, after the presign lifetime.
    let queued: Vec<(Uuid, bool)> = sqlx::query_as(
        "SELECT upload_id, next_attempt_at > now() + interval '5 minutes' \
           FROM employee_photo_purges ORDER BY upload_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let mut uploads = s.uploads.to_vec();
    uploads.sort();
    assert_eq!(
        queued,
        uploads.into_iter().map(|u| (u, true)).collect::<Vec<_>>()
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_retention_purge_destroys_the_side_records_and_leaves_work_record_text(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    let s = seeded(&pool, &f, "scope-purge").await;
    // Voided after go-live 31 days ago (owner-side, triggers off), past the default 30.
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "UPDATE employees SET employment_status = 'VOIDED', voided_at = now() - interval '31 days', \
         voided_by = $2, void_reason_code = 'NEVER_JOINED', void_mode = 'GOVERNED' WHERE id = $1",
    )
    .bind(s.employee)
    .bind(*f.principal.user_id.as_uuid())
    .execute(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(f.hr.destroy_due_void_pii().await.unwrap(), 1);
    let left: BTreeSet<String> = sentinels(&pool, s.employee)
        .await
        .into_iter()
        .map(|row| row.split(':').next().unwrap_or_default().to_owned())
        .collect();
    // Only the work records keep their text: that is a setup delete's alone.
    let work_records: BTreeSet<String> = [
        "attendance_declared_overtime_approvals",
        "attendance_entries",
        "attendance_overtime_approvals",
        "attendance_schedule_layers",
        "change_set_lines",
        "employee_corrections",
        "employee_exit_cases",
        "employee_lifecycle_events",
        "employee_number_changes",
        "hr_certificates",
        "org_unit_head_appointments",
        "payroll_run_exceptions",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(left, work_records);
    let snapshot: serde_json::Value =
        sqlx::query_scalar("SELECT snapshot FROM hr_certificates WHERE employee_id = $1")
            .bind(s.employee)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        snapshot,
        serde_json::json!({}),
        "the issued facts go everywhere"
    );
    let queued = count(
        &pool,
        "SELECT count(*) FROM employee_photo_purges p JOIN employee_photo_uploads u \
           ON u.org_id = p.org_id AND u.id = p.upload_id WHERE u.employee_id = $1",
        s.employee,
    )
    .await;
    assert_eq!(queued, 2);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_destroyed_persons_photo_objects_are_purged_after_commit_and_a_retry_is_harmless(
    pool: PgPool,
) {
    let f = fixture(pool.clone()).await;
    let s = seeded(&pool, &f, "scope-photo").await;
    f.hr.setup_delete_employee(
        f.principal.clone(),
        s.employee,
        delete_body(version(&pool, s.employee).await, false),
    )
    .await
    .unwrap();
    let calls = Mutex::new(Vec::<String>::new());
    let ok = |key: String| {
        calls.lock().unwrap().push(key);
        async { Ok::<(), String>(()) }
    };
    // Nothing is due inside the presign lifetime: a PUT presigned before could still land.
    let none = f.hr.drain_photo_purges(&ok).await.unwrap();
    assert_eq!((none.purged, none.retried), (0, 0));
    let due = || async {
        sqlx::query(
            "UPDATE employee_photo_purges SET next_attempt_at = now() - interval '1 second'",
        )
        .execute(&pool)
        .await
        .unwrap();
    };
    due().await;
    // The store refuses: both stay, each with a later attempt and the refusal recorded.
    let refused =
        f.hr.drain_photo_purges(|_key: String| async { Err::<(), String>("store down".into()) })
            .await
            .unwrap();
    assert_eq!((refused.purged, refused.retried), (0, 2));
    let waiting: Vec<(i32, bool, Option<String>)> = sqlx::query_as(
        "SELECT attempts, next_attempt_at > now(), last_error FROM employee_photo_purges",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(waiting, vec![(1, true, Some("store down".into())); 2]);
    due().await;
    let done = f.hr.drain_photo_purges(&ok).await.unwrap();
    assert_eq!((done.purged, done.retried), (2, 0));
    let org = f.principal.org_id.as_uuid();
    let mut expected: Vec<String> = s
        .uploads
        .iter()
        .map(|u| format!("{org}/hr/employee-photos/{}/{u}", s.employee))
        .collect();
    expected.sort();
    let mut purged = calls.lock().unwrap().clone();
    purged.sort();
    assert_eq!(purged, expected);
    // Gone from the queue: another pass purges nothing again.
    let again = f.hr.drain_photo_purges(&ok).await.unwrap();
    assert_eq!((again.purged, again.retried), (0, 0));
    assert_eq!(calls.lock().unwrap().len(), 2);
}
