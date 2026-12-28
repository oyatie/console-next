// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A dated change of a workplace's social insurance keeps what its rows leave out, as the runtime
//! role `console_rt` (FORCE RLS).

mod common;

use std::collections::BTreeMap;

use common::*;
use console_entity_adapter_postgres::{PgEntityStore, insured_at_in_tx};
use console_entity_application::Actor;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

const ORG: Uuid = Uuid::from_u128(0xA000_0000_0000_0000_0000_0000_0000_0E11);

struct World {
    owner: PgPool,
    store: PgEntityStore,
    actor: Actor,
    entity: Uuid,
    /// The head office and the site, each with its own unit.
    places: [(Uuid, Uuid); 2],
    workplace: Uuid,
}

impl World {
    /// The workplace as the page gets it.
    async fn read(&self) -> Value {
        let entity = self.store.get_entity(&self.actor, self.entity, true).await;
        let entity = serde_json::to_value(entity.unwrap()).unwrap();
        let places = entity["workplaces"].as_array().unwrap();
        let id = json!(self.workplace);
        places.iter().find(|w| w["id"] == id).unwrap().clone()
    }

    /// Changes the rows from `on`, on the version the read gives; what is refused, by field and code.
    async fn change(&self, on: &str, rows: Value) -> Result<(), Vec<(String, &'static str)>> {
        let read = self.read().await["insurance_version"].clone();
        self.change_after(read, on, rows)
            .await
            .map_err(|(_, fields)| fields)
    }

    async fn change_after(
        &self,
        read: Value,
        on: &str,
        rows: Value,
    ) -> Result<(), (&'static str, Vec<(String, &'static str)>)> {
        let change = serde_json::from_value(json!({
            "expected_version": read, "effective_from": on, "reason_code": "INSURANCE_NUMBER",
            "insurers": rows,
        }))
        .unwrap();
        let saved = self
            .store
            .revise_insurance(&cmd(&self.actor), self.workplace, change)
            .await;
        saved.map(|_| ()).map_err(|refused| {
            let (code, fields, _) = code(refused);
            (code, fields)
        })
    }

    /// The insurer's newest row: its columns by name, without what every row has of its own.
    async fn row(&self, insurer: &str) -> Value {
        sqlx::query_scalar(
            "SELECT to_jsonb(r) - ARRAY['org_id','id','workplace_id','version','command_id','effective_from', \
                    'change_mode','reason_code','actor_id','payload_digest','settings_snapshot','created_at'] \
             FROM workplace_insurance_revisions r WHERE workplace_id = $1 AND insurer = $2 ORDER BY version DESC LIMIT 1",
        )
        .bind(self.workplace)
        .bind(insurer)
        .fetch_one(&self.owner)
        .await
        .unwrap()
    }
}

/// `base` with the fields of `over` in place of its own.
fn with(base: &Value, over: Value) -> Value {
    let mut out = base.clone();
    let over = over.as_object().unwrap().clone();
    out.as_object_mut().unwrap().extend(over);
    out
}

/// A site insured under the head office, each insurer with everything its row can hold.
async fn joint_site(owner: PgPool) -> (World, Uuid) {
    let (store, actor) = tenant(&owner, ORG, "A").await;
    let (entity, places) = two_workplaces(&store, &actor).await;
    let [(main, _), (workplace, _)] = places;
    let world = World {
        owner,
        store,
        actor,
        entity,
        places,
        workplace,
    };
    let joint = |insurer: &str, more: Value| {
        with(
            &json!({ "insurer": insurer, "status": "ESTABLISHED", "mgmt_no": "12345678901",
                     "established_on": "2020-03-02", "unit_mode": "PART_OF", "main_workplace_id": main }),
            more,
        )
    };
    let rows = json!([
        joint("NPS", json!({ "nps_separate_application": true })),
        joint(
            "NHIS",
            json!({ "nhis_unit_workplace_code": "001", "nhis_branch_office_code": "0101",
                              "nhis_workplace_class": "1" })
        ),
        joint("EI", json!({})),
        joint(
            "IACI",
            json!({ "iaci_business_type_code": "41001", "iaci_business_type_label": "Building works",
                              "iaci_insurance_year": 2026, "iaci_business_form": "FIXED_TERM",
                              "iaci_term_from": "2026-01-01", "iaci_term_to": "2026-12-31",
                              "prime_contractor_mgmt_no": "98765432109" })
        ),
    ]);
    world.change("2026-01-05", rows).await.unwrap();
    (world, main)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_corrected_number_keeps_the_unit_and_every_other_fact(owner: PgPool) {
    let (w, main) = joint_site(owner).await;
    for insurer in ["NPS", "NHIS", "EI", "IACI"] {
        let before = w.row(insurer).await;
        let number = json!([{ "insurer": insurer, "status": "ESTABLISHED", "mgmt_no": "12345678909",
                              "established_on": "2020-03-02" }]);
        w.change("2026-02-02", number).await.unwrap();
        let after = w.row(insurer).await;
        assert_eq!(after, with(&before, json!({ "mgmt_no": "12345678909" })));
        assert_eq!(after["main_workplace_id"], json!(main));
    }

    // The main workplace was entered by mistake and is void since: a number can still be corrected,
    // and a unit cannot be put under it anew.
    sqlx::query(
        "UPDATE workplaces SET voided_at = now(), void_reason_code = 'ENTRY_ERROR' WHERE id = $1",
    )
    .bind(main)
    .execute(&w.owner)
    .await
    .unwrap();
    w.change(
        "2026-02-02",
        json!([{ "insurer": "EI", "mgmt_no": "12345678901" }]),
    )
    .await
    .unwrap();
    let anew = json!([{ "insurer": "EI", "main_workplace_id": main }]);
    let refused = w.change("2026-02-02", anew).await.unwrap_err();
    assert_eq!(
        refused,
        [("main_workplace_id".to_owned(), "workplace_of_other_entity")]
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn null_clears_and_a_unit_of_its_own_can_be_chosen(owner: PgPool) {
    let (w, _) = joint_site(owner).await;
    let before = w.row("NHIS").await;
    let gone = json!({ "nhis_branch_office_code": null });
    w.change(
        "2026-02-02",
        json!([with(&json!({ "insurer": "NHIS" }), gone.clone())]),
    )
    .await
    .unwrap();
    assert_eq!(w.row("NHIS").await, with(&before, gone));

    let before = w.row("EI").await;
    w.change(
        "2026-02-02",
        json!([{ "insurer": "EI", "unit_mode": "OWN" }]),
    )
    .await
    .unwrap();
    let own = json!({ "unit_mode": "OWN", "main_workplace_id": null });
    assert_eq!(w.row("EI").await, with(&before, own));

    // The main workplace of a joint unit cannot be cleared by itself.
    let refused = w
        .change(
            "2026-02-02",
            json!([{ "insurer": "NPS", "main_workplace_id": null }]),
        )
        .await;
    assert_eq!(
        refused.unwrap_err(),
        [("insurers[0].main_workplace_id".to_owned(), "required")]
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn insurance_started_again_takes_nothing_over_from_the_one_that_ended(owner: PgPool) {
    let (w, _) = joint_site(owner).await;
    let before = w.row("IACI").await;
    w.change(
        "2026-02-02",
        json!([{ "insurer": "IACI", "status": "ENDED" }]),
    )
    .await
    .unwrap();
    // The end keeps the number and every other fact on record.
    assert_eq!(
        w.row("IACI").await,
        with(&before, json!({ "status": "ENDED" }))
    );

    // Taken back on its own day, it never ended.
    let bare = json!([{ "insurer": "IACI", "status": "ESTABLISHED" }]);
    w.change("2026-02-02", bare.clone()).await.unwrap();
    assert_eq!(w.row("IACI").await, before);

    w.change(
        "2026-02-02",
        json!([{ "insurer": "IACI", "status": "ENDED" }]),
    )
    .await
    .unwrap();
    let missing = w.change("2026-05-04", bare).await.unwrap_err();
    assert_eq!(missing.len(), 2, "{missing:?}");
    let again = json!({ "insurer": "IACI", "status": "ESTABLISHED", "mgmt_no": "55555555501",
                        "established_on": "2026-05-04" });
    w.change("2026-05-04", json!([again])).await.unwrap();
    let row = w.row("IACI").await;
    for (field, value) in row.as_object().unwrap() {
        let due = match field.as_str() {
            "unit_mode" => json!("OWN"),
            named => again.get(named).cloned().unwrap_or_default(),
        };
        assert_eq!(*value, due, "{field}");
    }
}

/// Rates and numbers are entered ahead, and corrected back: neither closes the insurance to the next change.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_change_dated_earlier_leaves_the_next_one_open(owner: PgPool) {
    let (w, _) = joint_site(owner).await;
    let number = |n: &str| json!([{ "insurer": "NPS", "mgmt_no": n }]);
    w.change("2026-06-01", number("12345678902")).await.unwrap();
    w.change("2026-03-02", number("12345678903")).await.unwrap();
    w.change("2026-06-01", number("12345678904")).await.unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_change_planned_for_later_leaves_the_next_one_open(owner: PgPool) {
    let (w, _) = joint_site(owner).await;
    let number = |n: &str| json!([{ "insurer": "NPS", "mgmt_no": n }]);
    w.change("2099-01-01", number("12345678904")).await.unwrap();
    w.change("2098-01-01", number("12345678905")).await.unwrap();
    w.change("2026-06-01", number("12345678906")).await.unwrap();

    // The page is given today's row of each insurer, and what is planned after it.
    let read = w.read().await;
    let rows = |list: &str| -> Vec<(String, String, String)> {
        let text = |v: &Value| v.as_str().unwrap().to_owned();
        let row = |r: &Value| {
            (
                text(&r["insurer"]),
                text(&r["effective_from"]),
                text(&r["mgmt_no"]["value"]),
            )
        };
        read[list].as_array().unwrap().iter().map(row).collect()
    };
    let row = |insurer: &str, on: &str, number: &str| {
        (insurer.to_owned(), on.to_owned(), number.to_owned())
    };
    assert_eq!(
        rows("insurance"),
        [
            row("EI", "2026-01-05", "12345678901"),
            row("IACI", "2026-01-05", "12345678901"),
            row("NHIS", "2026-01-05", "12345678901"),
            row("NPS", "2026-06-01", "12345678906"),
        ]
    );
    assert_eq!(
        rows("insurance_scheduled"),
        [
            row("NPS", "2098-01-01", "12345678905"),
            row("NPS", "2099-01-01", "12345678904"),
        ]
    );
}

/// The page is on today's row; the day chosen decides which row the change is laid over.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_change_is_laid_over_the_row_in_force_on_its_day(owner: PgPool) {
    let (w, _) = joint_site(owner).await;
    // Entered without numbers first; the number came a day before the correction reaches back.
    let bare = |insurer: &str| json!([{ "insurer": insurer, "status": "ESTABLISHED_NUMBER_PENDING", "established_on": null }]);
    let whole = |insurer: &str, n: &str| json!([{ "insurer": insurer, "status": "ESTABLISHED", "mgmt_no": n, "established_on": "2020-03-02" }]);
    w.change("2026-02-02", bare("NPS")).await.unwrap();
    w.change("2026-02-05", whole("NPS", "12345678902"))
        .await
        .unwrap();
    let cut = json!([{ "insurer": "NPS", "status": "ESTABLISHED", "mgmt_no": "12345678903" }]);
    let refused = w.change("2026-02-04", cut).await.unwrap_err();
    assert_eq!(
        refused,
        [("insurers[0].established_on".to_owned(), "required")]
    );
    w.change("2026-02-04", whole("NPS", "12345678903"))
        .await
        .unwrap();
    assert_eq!(w.row("NPS").await["mgmt_no"], json!("12345678903"));

    // The number is planned; the branch office added for that day leaves it.
    w.change("2026-02-02", bare("NHIS")).await.unwrap();
    w.change("2099-01-01", whole("NHIS", "12345678904"))
        .await
        .unwrap();
    let planned = w.row("NHIS").await;
    let office = json!({ "nhis_branch_office_code": "0202" });
    w.change(
        "2099-01-01",
        json!([with(&json!({ "insurer": "NHIS" }), office.clone())]),
    )
    .await
    .unwrap();
    assert_eq!(w.row("NHIS").await, with(&planned, office));
}

/// Each insurer has fewer changes than the workplace: a change of the one changed least counts too.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_change_somebody_else_made_meanwhile_is_never_written_over(owner: PgPool) {
    let (w, _) = joint_site(owner).await;
    let number = |insurer: &str, n: &str| json!([{ "insurer": insurer, "mgmt_no": n }]);
    w.change("2026-02-02", number("NPS", "12345678902"))
        .await
        .unwrap();
    let read = w.read().await["insurance_version"].clone();
    w.change("2026-02-02", number("NHIS", "12345678903"))
        .await
        .unwrap();
    let mine = number("NHIS", "12345678904");
    let refused = w.change_after(read, "2026-02-02", mine).await.unwrap_err();
    assert_eq!(refused.0, "stale_revision");
    assert_eq!(w.row("NHIS").await["mgmt_no"], json!("12345678903"));
}

/// The rate of the employment insurance follows how many people its unit has.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_corrected_number_moves_nobody_to_another_employment_insurance_unit(owner: PgPool) {
    let (w, main) = joint_site(owner).await;
    let mut people = Vec::new();
    for (key, (place, unit)) in ["office", "site"].into_iter().zip(w.places) {
        let at = (w.entity, place, unit);
        people.push(person(&w.owner, &w.store, &w.actor, at, key).await);
    }
    let number = json!([{ "insurer": "EI", "status": "ESTABLISHED", "mgmt_no": "12345678909",
                          "established_on": "2020-03-02" }]);
    for change in [None, Some(number)] {
        if let Some(rows) = change {
            w.change("2026-02-02", rows).await.unwrap();
        }
        let mut tx = w.owner.begin().await.unwrap();
        let on = time::macros::date!(2026 - 03 - 02);
        let covers = insured_at_in_tx(&mut tx, &people, on).await.unwrap();
        let mut units = BTreeMap::new();
        for cover in covers.iter().filter(|c| c.insurer == "EI") {
            *units.entry(cover.insured_workplace_id).or_insert(0) += 1;
        }
        assert_eq!(units, BTreeMap::from([(Some(main), 2)]));
    }
}
