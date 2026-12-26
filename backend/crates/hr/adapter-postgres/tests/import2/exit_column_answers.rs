// SPDX-License-Identifier: LicenseRef-Proprietary
//! What the server answers while one person's exit column is asked about, file after file. The web
//! tests play the recording to the real page, which has to send exactly these requests.
#![allow(clippy::unwrap_used)]

use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::harness::synthetic_identity::synthetic_rrn;
use crate::harness::{importer, table};

const RECORDED: &str = include_str!("exit_column_answers.json");

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_recorded_answers_about_an_exit_column_are_the_servers(pool: PgPool) {
    let i = importer(pool).await;
    let caller = || i.f.principal.clone();
    let number = synthetic_rrn("Synthetic person");
    let recorded: Vec<Value> = serde_json::from_str(RECORDED).unwrap();
    let (mut run, mut runs) = (Uuid::nil(), 0);
    let mut answered = Vec::new();
    for step in &recorded {
        let sent = &step["sent"];
        let answer = match step["to"].as_str().unwrap() {
            "preview" => {
                let left = step["exit_date"].as_str().unwrap();
                let person = ["Synthetic person", &number, "01012345678", left];
                let head: [&str; 4] = ["name", "rrn", "phone", "exit date"];
                let file = [table("Synthetic roster", 0, &[&head, &person])];
                let mapping = serde_json::from_value(sent.clone()).unwrap();
                let read = (i.preview_unconfirmed_for("synthetic.xlsx", &file, &mapping, None))
                    .await
                    .unwrap();
                (run, runs) = (read.run_id, runs + 1);
                // The lists of every field are no answer to this file: each new field would change them.
                let mut read = json!(read);
                read["available_targets"].take();
                read["mapping_profile"].take();
                read
            }
            "cells" => {
                let cells = serde_json::from_value(sent.clone()).unwrap();
                json!(
                    i.f.hr
                        .repair_import_cells(caller(), run, cells)
                        .await
                        .unwrap()
                )
            }
            _ => {
                let decisions = serde_json::from_value(sent.clone()).unwrap();
                json!(
                    i.f.hr
                        .dry_run_import(caller(), run, decisions)
                        .await
                        .unwrap()
                )
            }
        };
        let answer = (answer.to_string()).replace(&run.to_string(), &format!("run-{runs}"));
        let mut step = step.clone();
        step["answer"] = serde_json::from_str(&answer).unwrap();
        answered.push(step);
    }
    assert!(
        recorded == answered,
        "the server answers differently now; if that is meant, the recording becomes:\n{}",
        serde_json::to_string_pretty(&answered).unwrap()
    );
}
