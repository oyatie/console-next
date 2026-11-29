// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod close_support;
mod common;

use close_support::*;
use common::{cmd, code};
use console_entity_adapter_postgres::closure_filings::{FilingAction, FilingUpdate};
use console_entity_application::{Actor, EntityScope};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

fn update(row: &Value, action: FilingAction, evidence: Option<&str>) -> FilingUpdate {
    FilingUpdate {
        filing_id: row["id"].as_str().unwrap().parse().unwrap(),
        expected_version: i32::try_from(row["version"].as_i64().unwrap()).unwrap(),
        action,
        due_on: None,
        evidence_reference: evidence.map(str::to_owned),
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn scoped_registration_facts_and_receipts_follow_the_closure_lifecycle(owner: PgPool) {
    let w = world(&owner).await;
    let today: String = sqlx::query_scalar("SELECT entity_today()::text")
        .fetch_one(&owner)
        .await
        .unwrap();
    // The branch shares its tax certificate with HQ. Only two of its four insurance
    // accounts remain its own at closure. A future revision cannot restore a filing early.
    for (insurer, status, unit, main, delta) in [
        ("EI", "ENDED", "OWN", None, 0),
        (
            "IACI",
            "ESTABLISHED_NUMBER_PENDING",
            "PART_OF",
            Some(w.hq),
            0,
        ),
        ("EI", "ESTABLISHED_NUMBER_PENDING", "OWN", None, 7),
    ] {
        sqlx::query("INSERT INTO workplace_insurance_revisions(org_id,workplace_id,insurer,version,command_id,
             effective_from,status,unit_mode,main_workplace_id,change_mode,reason_code,payload_digest,settings_snapshot)
             SELECT $1,$2,$3,coalesce(max(version),0)+1,gen_random_uuid(),entity_today()+$7::int,$4,$5,$6,
                    'MIGRATION','FIXTURE',sha256('fixture'::bytea),'{}'::jsonb
             FROM workplace_insurance_revisions WHERE workplace_id=$2 AND insurer=$3")
            .bind(ORG).bind(w.branch).bind(insurer).bind(status).bind(unit).bind(main).bind(delta)
            .execute(&owner).await.unwrap();
    }
    let before = w.store.closure_filings(&w.actor, w.branch).await.unwrap();
    assert!(before["items"].as_array().unwrap().is_empty());
    set_status(&w, w.branch, "Branch", "CLOSED", Some(&today))
        .await
        .unwrap();
    let view = w.store.closure_filings(&w.actor, w.branch).await.unwrap();
    let items = view["items"].as_array().unwrap();
    assert_eq!(
        items
            .iter()
            .map(|i| i["kind"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["NHIS", "NPS"]
    );
    assert_eq!(
        items[0]["owner_user_id"],
        w.actor.user.as_uuid().to_string()
    );
    assert!(items[0]["confirmed_due_on"].is_null());
    assert_eq!(
        items[0]["source_url"],
        "https://www.law.go.kr/lsLinkCommonInfo.do?lsJoLnkSeq=1031508015"
    );
    let scoped = Actor {
        scope: EntityScope::Only(vec![w.hq]),
        ..w.actor.clone()
    };
    assert!(w.store.closure_filings(&scoped, w.branch).await.is_err());
    let key = cmd(&w.actor);
    let mut deadline = update(&items[0], FilingAction::ConfirmDeadline, None);
    deadline.due_on = Some(today.clone());
    let confirmed = w
        .store
        .update_closure_filing(&key, w.branch, deadline)
        .await
        .unwrap();
    assert_eq!(confirmed["items"][0]["confirmed_due_on"], today);
    let stale = w
        .store
        .update_closure_filing(
            &cmd(&w.actor),
            w.branch,
            update(&items[0], FilingAction::Filed, Some("receipt-7")),
        )
        .await
        .unwrap_err();
    assert_eq!(code(stale).0, "closure_filing_changed");
    let row = &confirmed["items"][0];
    let invalid = w
        .store
        .update_closure_filing(
            &cmd(&w.actor),
            w.branch,
            update(row, FilingAction::Filed, Some("  ")),
        )
        .await
        .unwrap_err();
    assert_eq!(code(invalid).0, "validation_failed");
    let key = cmd(&w.actor);
    for _ in 0..2 {
        let saved = w
            .store
            .update_closure_filing(
                &key,
                w.branch,
                update(row, FilingAction::Filed, Some("receipt-7")),
            )
            .await
            .unwrap();
        assert_eq!(saved["items"][0]["evidence_reference"], "receipt-7");
    }
    set_status(&w, w.branch, "Branch", "CONTINUING", None)
        .await
        .unwrap();
    let history = w.store.closure_filings(&w.actor, w.branch).await.unwrap();
    assert!(
        history["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["withdrawn_at"].is_string())
    );
    assert_eq!(history["items"][0]["evidence_reference"], "receipt-7");
    set_status(&w, w.branch, "Branch", "CLOSED", Some(&today))
        .await
        .unwrap();
    let again = w.store.closure_filings(&w.actor, w.branch).await.unwrap();
    assert_eq!(again["items"].as_array().unwrap().len(), 4);
    assert_ne!(again["items"][0]["id"], items[0]["id"]);
    assert!(again["items"][0]["evidence_reference"].is_null());
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn tax_projection_distinguishes_holder_unit_taxation_and_shared_workplace(owner: PgPool) {
    let w = world(&owner).await;
    let tax = |id: Uuid| {
        let p = owner.clone();
        async move {
            sqlx::query_scalar::<_,String>("SELECT kind FROM workplace_closure_facts($1,$2,entity_today()) WHERE kind LIKE 'NTS_%'")
            .bind(ORG).bind(id).fetch_optional(&p).await.unwrap()
        }
    };
    assert_eq!(tax(w.hq).await.as_deref(), Some("NTS_CLOSE"));
    assert_eq!(tax(w.branch).await, None);
    let mut amended = common::certificate("000-81-00009");
    amended.unit_taxation = Some(true);
    let regrev = console_entity_application::Revision {
        expected_version: Some(1),
        effective_from: Some(
            sqlx::query_scalar("SELECT entity_today()::text")
                .fetch_one(&owner)
                .await
                .unwrap(),
        ),
        reason_code: Some("TAX".to_owned()),
        input: amended,
    };
    w.store
        .revise_registration(
            &cmd(&w.actor),
            w.reg,
            regrev,
            console_entity_application::RegistrationStatusInput {
                status: Some("CONTINUING".to_owned()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    sqlx::query("UPDATE workplaces SET sub_serial='0001' WHERE id=$1")
        .bind(w.branch)
        .execute(&owner)
        .await
        .unwrap();
    assert_eq!(tax(w.branch).await.as_deref(), Some("NTS_AMEND"));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn backfill_recovers_a_legacy_closure_and_preserves_its_receipts_on_replay(owner: PgPool) {
    let w = world(&owner).await;
    let today: String = sqlx::query_scalar("SELECT entity_today()::text")
        .fetch_one(&owner)
        .await
        .unwrap();
    // Recreate the data shape immediately before this migration's trigger was installed.
    sqlx::query("ALTER TABLE workplaces DISABLE TRIGGER trg_workplace_closure_filings")
        .execute(&owner)
        .await
        .unwrap();
    set_status(&w, w.branch, "Branch", "CLOSED", Some(&today))
        .await
        .unwrap();
    sqlx::query("ALTER TABLE workplaces ENABLE TRIGGER trg_workplace_closure_filings")
        .execute(&owner)
        .await
        .unwrap();
    let migration = include_str!(
        "../../../platform/db/migrations/20261129030000000_workplace_closure_filings.sql"
    );
    let start = migration.find("DO $$").unwrap();
    let end = start + migration[start..].find("END $$;").unwrap() + "END $$;".len();
    let block = &migration[start..end];
    sqlx::raw_sql(block).execute(&owner).await.unwrap();
    let restored = w.store.closure_filings(&w.actor, w.branch).await.unwrap();
    let rows = restored["items"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    let saved = w
        .store
        .update_closure_filing(
            &cmd(&w.actor),
            w.branch,
            update(&rows[0], FilingAction::NotRequired, Some("case-101")),
        )
        .await
        .unwrap();
    sqlx::raw_sql(block).execute(&owner).await.unwrap();
    assert_eq!(
        w.store.closure_filings(&w.actor, w.branch).await.unwrap(),
        saved
    );
}
