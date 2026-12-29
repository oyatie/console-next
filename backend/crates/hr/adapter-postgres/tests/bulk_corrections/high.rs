//! High-risk fields in bulk: a BW-17 request per employee when another holder
//! exists; the sole holder's step-up bound to the preview, or refuse mode.

use console_hr_adapter_postgres::corrections::{CorrectionHolders, SecondPersonContext};
use console_platform_test_support::soft_passkey::passkey_service;
use http::StatusCode;
use serde_json::json;
use sqlx::PgPool;

use crate::support::{SECOND, setup_world, world};
use crate::{SOLE, commit, count, owner, preview, request, row, selection, step_up, text};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn in_setup_high_fields_apply_now_for_any_holder_count(pool: PgPool) {
    let w = setup_world(&pool).await;
    for id in [w.in_a, w.in_b] {
        owner(
            &pool,
            "UPDATE employees SET hire_date = '2024-01-01' WHERE id = $1",
            id,
        )
        .await;
    }
    let refuse = SecondPersonContext {
        sole_holder_refuse: true,
        ..SOLE
    };
    for (n, holders) in [(1, SECOND), (2, SOLE), (3, refuse)] {
        let body = selection(json!({ "hire_date": format!("2024-02-0{n}") }), &[]);
        let p = preview(&w, &body, holders).await;
        assert_eq!(
            (p.counts.pending, p.counts.refused, p.step_up_required),
            (0, 0, false),
            "{holders:?}"
        );
        let paths: Vec<&str> = row(&p, w.in_a).fields.iter().map(|f| f.path).collect();
        assert_eq!(paths, vec!["NOW"]);
        commit(&w, &body, &p.preview_digest, &format!("setup-{n}"), holders)
            .await
            .unwrap();
        assert_eq!(
            text(&pool, "hire_date", w.in_a).await,
            Some(format!("2024-02-0{n}"))
        );
    }
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM change_requests WHERE kind = 'PROFILE_CORRECTION'"
        )
        .await,
        0
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn high_fields_wait_for_a_second_person_per_employee(pool: PgPool) {
    let w = world(&pool).await;
    for id in [w.in_a, w.in_b] {
        owner(
            &pool,
            "UPDATE employees SET hire_date = '2024-01-01' WHERE id = $1",
            id,
        )
        .await;
    }
    let body = selection(json!({ "hire_date": "2024-02-01", "job": "생산" }), &[]);
    let p = preview(&w, &body, SECOND).await;
    assert_eq!(p.counts.pending, 2);
    let paths: Vec<&str> = row(&p, w.in_a).fields.iter().map(|f| f.path).collect();
    assert_eq!(paths, vec!["SECOND_PERSON", "NOW"]);
    let done = commit(&w, &body, &p.preview_digest, "k-1", SECOND)
        .await
        .unwrap();
    assert!(
        done["rows"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["pending_request_id"].is_string())
    );
    // The low field is written now, the hire date waits.
    assert_eq!(text(&pool, "job", w.in_a).await.as_deref(), Some("생산"));
    assert_eq!(
        text(&pool, "hire_date", w.in_a).await.as_deref(),
        Some("2024-01-01")
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM change_requests WHERE kind = 'PROFILE_CORRECTION' \
                     AND payload ? 'bulk_correction_id' AND payload -> 'changes' ? 'hire_date'"
        )
        .await,
        2
    );

    // Sole holder: the commit needs the step-up; refuse mode refuses the rows.
    let body = selection(json!({ "hire_date": "2024-03-01" }), &[]);
    let p = preview(&w, &body, SOLE).await;
    assert!(p.step_up_required);
    let err = commit(&w, &body, &p.preview_digest, "k-2", SOLE)
        .await
        .unwrap_err();
    assert_eq!(
        (err.status, err.code),
        (StatusCode::UNAUTHORIZED, "step_up_required")
    );
    let refuse = SecondPersonContext {
        sole_holder_refuse: true,
        ..SOLE
    };
    let p = preview(&w, &body, refuse).await;
    assert_eq!(p.counts.refused, 2);
    assert_eq!(
        row(&p, w.in_a).code,
        Some("employee_correction_sole_holder_refused")
    );
    let err = commit(&w, &body, &p.preview_digest, "k-3", refuse)
        .await
        .unwrap_err();
    assert_eq!(err.status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_sole_holder_commits_high_fields_with_a_step_up_bound_to_the_preview(pool: PgPool) {
    let w = world(&pool).await;
    owner(
        &pool,
        "UPDATE employees SET hire_date = '2024-01-01' WHERE id = $1",
        w.in_a,
    )
    .await;
    let body = json!({
        "rows": [{ "employee_id": w.in_a, "changes": { "hire_date": "2024-01-15" } }],
        "reason_code": "DATA_ENTRY_ERROR",
    });
    let p = preview(&w, &body, SOLE).await;
    let mut key = step_up::enroll(&pool, &w, w.hr_one).await;
    let envelope = step_up::sign(&pool, &mut key, p.preview_id, &p.preview_digest).await;
    let mut signed = body.clone();
    signed["preview_digest"] = json!(p.preview_digest);
    let mut signed = request(signed);
    signed.step_up = Some(envelope);
    let done =
        w.hr.commit_bulk_correction(
            w.hr(w.hr_one),
            &passkey_service(),
            Some("bulk-correction-sole".into()),
            signed,
            SOLE,
        )
        .await
        .unwrap();
    assert_eq!(done["review_required"], json!(true));
    assert_eq!(
        text(&pool, "hire_date", w.in_a).await.as_deref(),
        Some("2024-01-15")
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM employee_corrections WHERE review_required AND batch_id IS NOT NULL").await,
        1
    );
}

/// Two grid rows: a job title with a hire date, and a hire date alone.
fn dated_rows(w: &crate::support::World) -> serde_json::Value {
    json!({
        "rows": [
            { "employee_id": w.in_a, "changes": { "hire_date": "2024-01-15", "job": "Welding" } },
            { "employee_id": w.in_b, "changes": { "hire_date": "2024-01-15" } },
        ],
        "reason_code": "DATA_ENTRY_ERROR",
    })
}

async fn hired(pool: &PgPool, w: &crate::support::World) {
    for id in [w.in_a, w.in_b] {
        let sql = "UPDATE employees SET hire_date = '2024-01-01' WHERE id = $1";
        owner(pool, sql, id).await;
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn without_the_step_up_the_other_cells_are_saved_and_the_hire_date_is_held(pool: PgPool) {
    let w = world(&pool).await;
    hired(&pool, &w).await;
    let body = dated_rows(&w);
    let p = preview(&w, &body, SOLE).await;
    assert!(p.step_up_required);
    let done = commit(&w, &body, &p.preview_digest, "k-held", SOLE)
        .await
        .unwrap();
    let of = |id: uuid::Uuid| {
        let rows = done["rows"].as_array().unwrap();
        rows.iter().find(|r| r["employee_id"] == json!(id)).unwrap()
    };
    assert_eq!(
        *of(w.in_a),
        json!({ "employee_id": w.in_a, "outcome": "CHANGE", "applied": ["job"], "held": ["hire_date"] })
    );
    assert_eq!(
        *of(w.in_b),
        json!({ "employee_id": w.in_b, "outcome": "REFUSED", "applied": [], "held": ["hire_date"],
                "code": "step_up_required" })
    );
    assert_eq!(
        (&done["counts"]["change"], &done["counts"]["refused"]),
        (&json!(1), &json!(1))
    );
    assert_eq!(done["review_required"], json!(false));
    assert_eq!(text(&pool, "job", w.in_a).await.as_deref(), Some("Welding"));
    for id in [w.in_a, w.in_b] {
        let hire = text(&pool, "hire_date", id).await;
        assert_eq!(hire.as_deref(), Some("2024-01-01"));
    }
    // The job's record counts what was written, and no ledger row waits for a review.
    let job = "SELECT count(*) FROM employee_correction_batches \
               WHERE fields = '{job}' AND change_count = 1 AND refused_count = 1 AND NOT review_required";
    assert_eq!(count(&pool, job).await, 1);
    let ledger = "SELECT count(*) FROM employee_corrections WHERE batch_id IS NOT NULL";
    assert_eq!(count(&pool, ledger).await, 1);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_refused_sole_holder_field_leaves_the_rest_of_its_row_to_be_saved(pool: PgPool) {
    let w = world(&pool).await;
    hired(&pool, &w).await;
    let refuse = SecondPersonContext {
        sole_holder_refuse: true,
        ..SOLE
    };
    let body = dated_rows(&w);
    let p = preview(&w, &body, refuse).await;
    let both = row(&p, w.in_a);
    let refused: Vec<_> = (both.refusals.iter())
        .map(|r| (r.field.as_deref(), r.code))
        .collect();
    let code = "employee_correction_sole_holder_refused";
    assert_eq!(
        (both.outcome, refused),
        ("CHANGE", vec![(Some("hire_date"), code)])
    );
    assert_eq!((both.fields.len(), both.code), (1, None));
    assert_eq!((p.counts.change, p.counts.refused), (1, 1));
    commit(&w, &body, &p.preview_digest, "k-refused", refuse)
        .await
        .unwrap();
    assert_eq!(text(&pool, "job", w.in_a).await.as_deref(), Some("Welding"));
    let hire = text(&pool, "hire_date", w.in_a).await;
    assert_eq!(hire.as_deref(), Some("2024-01-01"));
}

/// Another holder of the staff record who may not change pay is no second person for a pay.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_pay_counts_only_the_second_persons_who_may_decide_it(pool: PgPool) {
    let w = world(&pool).await;
    owner(
        &pool,
        "WITH hired AS (UPDATE employees SET hire_date = '2024-01-01' WHERE id = $1) \
         INSERT INTO employee_employment_profiles \
                (org_id, employee_id, base_pay, base_pay_won, pay_unit, idempotency_key, request_hash, created_by) \
         SELECT org_id, id, 3000000, 3000000, 'MONTHLY', id::text, repeat('a', 64), id FROM employees WHERE id = $1 \
         ON CONFLICT (employee_id) DO UPDATE SET base_pay = 3000000, base_pay_won = 3000000, pay_unit = 'MONTHLY'",
        w.in_a,
    )
    .await;
    let holders = CorrectionHolders {
        pay: SOLE,
        ..SECOND.into()
    };
    let changes = json!({ "hire_date": "2024-02-01", "base_pay": 3_100_000 });
    let body = json!({ "rows": [{ "employee_id": w.in_a, "changes": changes }], "reason_code": "DATA_ENTRY_ERROR" });
    let p = (w
        .hr
        .preview_bulk_correction(w.hr(w.hr_one), request(body), holders.clone()))
    .await
    .unwrap();
    let paths: Vec<_> = (row(&p, w.in_a).fields.iter())
        .map(|field| (field.field.as_str(), field.path))
        .collect();
    assert_eq!(
        paths,
        [
            ("base_pay", "SOLE_HOLDER_REVIEW"),
            ("hire_date", "SECOND_PERSON")
        ]
    );

    // One record at a time: with somebody for the date only, the pay asks for the step-up.
    let at: time::OffsetDateTime =
        sqlx::query_scalar("SELECT updated_at FROM employees WHERE id = $1")
            .bind(w.in_a)
            .fetch_one(&pool)
            .await
            .unwrap();
    let at = at
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let one =
        json!({ "changes": changes, "expected_updated_at": at, "reason_code": "DATA_ENTRY_ERROR" });
    let one = serde_json::from_value(one).unwrap();
    let hr = w.hr(w.hr_one);
    let refused = (w
        .hr
        .correct_employee(hr, &passkey_service(), w.in_a, one, holders))
    .await
    .unwrap_err();
    assert_eq!(refused.code, "step_up_required");
}
