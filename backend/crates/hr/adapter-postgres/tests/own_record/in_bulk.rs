// SPDX-License-Identifier: LicenseRef-Proprietary
//! One's own row in a bulk sheet meets the self rule a single change meets.

use console_hr_adapter_postgres::bulk_corrections::BulkCorrectionRequest;
use console_hr_adapter_postgres::corrections::SecondPersonContext;
use console_platform_test_support::soft_passkey::passkey_service;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::world::{World, refused, world};

const SECOND: SecondPersonContext = SecondPersonContext {
    other_eligible_holders: 1,
    sole_holder_refuse: false,
    routed: true,
};

async fn job(w: &World, employee: Uuid) -> String {
    sqlx::query_scalar("SELECT job FROM employees WHERE id = $1")
        .bind(employee)
        .fetch_one(&w.owner)
        .await
        .unwrap()
}

/// The own row is refused and says why; everybody else in the sheet is written.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_bulk_correction_writes_everybody_but_its_author(pool: PgPool) {
    let w = world(pool).await;
    let (worker, own) = w.hr_worker().await;
    let other = w.employee("Other Person").await;
    // High-risk fields as well as the ones that apply at once.
    let sheet = |digest: Option<&str>| -> BulkCorrectionRequest {
        let changes = json!({ "job": "Office", "hire_date": "2024-01-02" });
        let mut body: Value = json!({
            "rows": [{ "employee_id": own, "changes": changes }, { "employee_id": other, "changes": changes }],
            "reason_code": "DATA_ENTRY_ERROR",
        });
        if let Some(digest) = digest {
            body["preview_digest"] = json!(digest);
        }
        serde_json::from_value(body).unwrap()
    };
    let p =
        w.hr.preview_bulk_correction(worker.clone(), sheet(None), SECOND)
            .await
            .unwrap();
    let mine = p.rows.iter().find(|r| r.employee_id == own).unwrap();
    assert_eq!(
        (mine.outcome, mine.code),
        ("REFUSED", Some("own_record_forbidden"))
    );
    assert_eq!(p.counts.refused, 1);

    let before = job(&w, own).await;
    let key = Some("own-row-in-a-sheet".to_owned());
    let done =
        w.hr.commit_bulk_correction(
            worker,
            &passkey_service(),
            key,
            sheet(Some(&p.preview_digest)),
            SECOND,
        )
        .await
        .unwrap();
    assert_eq!(done["counts"]["refused"], 1);
    assert_eq!(
        (job(&w, own).await, job(&w, other).await),
        (before, "Office".into())
    );
    let asked = "SELECT count(*) FROM change_requests WHERE subject_id = $1";
    assert_eq!(
        (w.count(asked, own).await, w.count(asked, other).await),
        (0, 1)
    );
}

/// The sole holder corrects their own row, and that is flagged for review as a single one is.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_sole_holders_own_row_is_written_and_flagged(pool: PgPool) {
    let w = world(pool).await;
    let own = w.employee("Own Person").await;
    w.link(*w.ops.user_id.as_uuid(), own).await;
    let sheet = |digest: Option<&str>| -> BulkCorrectionRequest {
        serde_json::from_value(json!({
            "rows": [{ "employee_id": own, "changes": { "job": "Office" } }],
            "reason_code": "DATA_ENTRY_ERROR", "preview_digest": digest,
        }))
        .unwrap()
    };
    let p =
        w.hr.preview_bulk_correction(w.ops.clone(), sheet(None), SECOND)
            .await
            .unwrap();
    let flagged = "SELECT count(*) FROM audit_events WHERE target_id = $1::text \
                   AND action = 'authz.own_record.break_glass'";
    assert_eq!(w.count(flagged, own).await, 0, "a preview writes nothing");
    let key = Some("sole-holder-own-row".to_owned());
    w.hr.commit_bulk_correction(
        w.ops.clone(),
        &passkey_service(),
        key,
        sheet(Some(&p.preview_digest)),
        SECOND,
    )
    .await
    .unwrap();
    assert_eq!(job(&w, own).await, "Office");
    assert_eq!(w.count(flagged, own).await, 1);
}

/// A check made by a colleague holds nothing back for them; sent by the person themselves it writes nothing at all.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn ones_own_row_is_not_written_on_a_colleagues_check(pool: PgPool) {
    let w = world(pool).await;
    let (worker, own) = w.hr_worker().await;
    let other = w.employee("Other Person").await;
    let sheet = |digest: Option<&str>| -> BulkCorrectionRequest {
        serde_json::from_value(json!({
            "rows": [{ "employee_id": own, "changes": { "job": "Office" } }, { "employee_id": other, "changes": { "job": "Office" } }],
            "reason_code": "DATA_ENTRY_ERROR", "preview_digest": digest,
        }))
        .unwrap()
    };
    let p =
        w.hr.preview_bulk_correction(w.ops.clone(), sheet(None), SECOND)
            .await
            .unwrap();
    assert_eq!((p.counts.change, p.counts.refused), (2, 0));
    let before = (job(&w, own).await, job(&w, other).await);
    let sent =
        w.hr.commit_bulk_correction(
            worker,
            &passkey_service(),
            Some("a-colleagues-check".to_owned()),
            sheet(Some(&p.preview_digest)),
            SECOND,
        )
        .await;
    let (status, code, rows) = refused(sent);
    assert_eq!((status, code), (409, "rows_changed_since_preview"));
    let mine = (rows.as_array().unwrap().iter()).find(|r| r["employee_id"] == json!(own));
    assert_eq!(mine.unwrap()["code"], "own_record_forbidden");
    assert_eq!((job(&w, own).await, job(&w, other).await), before);
}
