// SPDX-License-Identifier: LicenseRef-Proprietary
//! An act taken back takes back what it wrote. A value put right since is not its own, and stays.

use console_hr_adapter_postgres::lifecycle::correct::CorrectLifecycleEventRequest;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{Fixture, event, fixture};

impl Fixture {
    async fn put_right(&self, employee: Uuid, to: &str) {
        let sql = format!("UPDATE employees SET {to} WHERE id = '{employee}'");
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
            .execute(&self.owner)
            .await
            .unwrap();
    }

    async fn acted(&self, employee: Uuid, kind: &str, extra: Value) -> Value {
        self.record(employee, event(kind, "2026-09-01", extra))
            .await
            .unwrap()
    }

    async fn correct(&self, employee: Uuid, act: &Value, kind: &str, extra: Value) -> Value {
        let request: CorrectLifecycleEventRequest = serde_json::from_value(
            json!({"replacement": event(kind, "2026-09-01", extra), "reason_code": "INPUT_ERROR"}),
        )
        .unwrap();
        let id = act["id"].as_str().unwrap().parse().unwrap();
        let recorded = self
            .hr
            .correct_lifecycle_event(self.principal.clone(), employee, id, request, None)
            .await
            .unwrap();
        serde_json::to_value(recorded).unwrap()
    }

    async fn title(&self, employee: Uuid) -> (Option<String>, Option<Uuid>) {
        sqlx::query_as("SELECT position, job_title_id FROM employees WHERE id = $1")
            .bind(employee)
            .fetch_one(&self.owner)
            .await
            .unwrap()
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_grade_role_or_job_put_right_since_stays(pool: PgPool) {
    let f = fixture(pool).await;
    let mut ids = Vec::new();
    for kind in ["GRADE", "POSITION", "JOB", "JOB_FAMILY"] {
        let mut of = [Uuid::nil(); 3];
        for (n, id) in of.iter_mut().enumerate() {
            *id = f.entry(kind, &format!("{kind} {n}"), None).await;
        }
        ids.push(of);
    }
    let [grade, role, job, family] = ids[..] else {
        unreachable!()
    };
    let columns = |n: usize| {
        [
            format!("grade_id = '{}'", grade[n]),
            format!("position_kind_id = '{}'", role[n]),
            format!("job_id = '{}', job = 'JOB {n}'", job[n]),
            format!("job_family_id = '{}'", family[n]),
        ]
    };
    for (changed, newer) in columns(2).iter().enumerate() {
        let e = f.employee(None).await;
        f.put_right(e, &columns(0).join(", ")).await;
        let act = if changed == 0 {
            f.acted(e, "PROMOTE", json!({"to_grade_id": grade[1]}))
                .await
        } else {
            let to = json!({"to_position_kind_id": role[1], "to_job_id": job[1], "to_job_family_id": family[1]});
            f.acted(e, "APPOINT", to).await
        };
        f.put_right(e, newer).await;
        f.rescind(e, &act).await;
        let at = |field: usize| if field == changed { 2 } else { 0 };
        let expected = (
            Some(grade[at(0)]),
            Some(role[at(1)]),
            Some(job[at(2)]),
            Some(format!("JOB {}", at(2))),
            Some(family[at(3)]),
        );
        assert_eq!(f.head(e).await, expected, "{newer}");
    }
    // A job in the company's own words has no catalog entry to be told apart by.
    let e = f.employee(None).await;
    let act = f.acted(e, "APPOINT", json!({"to_job": "Welding"})).await;
    f.put_right(e, "job = 'Pipe fitting'").await;
    f.rescind(e, &act).await;
    assert_eq!(f.head(e).await.3.as_deref(), Some("Pipe fitting"));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_employment_type_or_contract_end_put_right_since_stays(pool: PgPool) {
    let f = fixture(pool).await;
    let put_right = async |employee: Uuid, kind: &str, start: Option<&str>, end: Option<&str>| {
        sqlx::query(
            "UPDATE employee_employment_profiles SET employment_type = $2, \
             contract_start_date = $3::DATE, contract_end_date = $4::DATE WHERE employee_id = $1",
        )
        .bind(employee)
        .bind(kind)
        .bind(start)
        .bind(end)
        .execute(&f.owner)
        .await
        .unwrap();
    };
    let e = f.employee(Some("REGULAR")).await;
    let to = json!({"to_employment_type": "CONTRACT", "contract_end_date": "2027-06-30"});
    let act = f.acted(e, "EMPLOYMENT_TYPE_CHANGE", to).await;
    put_right(e, "PART_TIME", None, None).await;
    f.rescind(e, &act).await;
    assert_eq!(f.employment(e).await, ("PART_TIME".to_owned(), None, None));

    let e = f.employee(Some("CONTRACT")).await;
    let to = json!({"contract_end_date": "2027-01-01"});
    let act = f.acted(e, "CONTRACT_RENEWAL", to).await;
    let (start, end) = (Some("2025-01-02"), Some("2026-12-30"));
    put_right(e, "CONTRACT", start, end).await;
    f.rescind(e, &act).await;
    let stays = (
        "CONTRACT".to_owned(),
        start.map(str::to_owned),
        end.map(str::to_owned),
    );
    assert_eq!(f.employment(e).await, stays);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_correction_puts_back_what_it_names_and_leaves_the_rest(pool: PgPool) {
    let f = fixture(pool).await;
    let mut ids = Vec::new();
    for (kind, n) in [
        ("GRADE", 0),
        ("GRADE", 1),
        ("GRADE", 2),
        ("POSITION", 1),
        ("POSITION", 2),
    ] {
        ids.push(f.entry(kind, &format!("{kind} {n}"), None).await);
    }
    // The grade was put right on the record first, then in the history.
    let e = f.employee(None).await;
    f.put_right(e, &format!("grade_id = '{}'", ids[0])).await;
    let act = f.acted(e, "PROMOTE", json!({"to_grade_id": ids[1]})).await;
    f.put_right(e, &format!("grade_id = '{}'", ids[2])).await;
    let corrected = f
        .correct(e, &act, "PROMOTE", json!({"to_grade_id": ids[2]}))
        .await;
    assert_eq!(corrected["from_grade_id"], json!(ids[0]));
    assert_eq!(f.head(e).await.0, Some(ids[2]));
    for (key, kind) in [
        ("position_kind_id", "POSITION"),
        ("job_id", "JOB"),
        ("job_family_id", "JOB_FAMILY"),
    ] {
        let wrong = f.entry(kind, "Wrong", None).await;
        let right = f.entry(kind, "Right", None).await;
        let to = format!("to_{key}");
        let act = f.acted(e, "APPOINT", json!({&to: wrong})).await;
        f.put_right(e, &format!("{key} = '{right}'")).await;
        let corrected = f.correct(e, &act, "APPOINT", json!({&to: right})).await;
        assert_eq!(corrected[format!("from_{key}")], Value::Null, "{key}");
        assert_eq!(corrected[to], json!(right), "{key}");
    }
    let hired = f.employee(Some("REGULAR")).await;
    let to = |kind: &str| json!({"to_employment_type": kind});
    let act = f
        .acted(hired, "EMPLOYMENT_TYPE_CHANGE", to("PART_TIME"))
        .await;
    sqlx::query(
        "UPDATE employee_employment_profiles SET employment_type = 'INTERN' WHERE employee_id = $1",
    )
    .bind(hired)
    .execute(&f.owner)
    .await
    .unwrap();
    let corrected = f
        .correct(hired, &act, "EMPLOYMENT_TYPE_CHANGE", to("INTERN"))
        .await;
    assert_eq!(corrected["from_employment_type"], json!("REGULAR"));
    // Only the role is corrected: the job keeps what was put right since.
    let e = f.employee(None).await;
    let act = json!({"to_position_kind_id": ids[3], "to_job": "Welding"});
    let act = f.acted(e, "APPOINT", act).await;
    f.put_right(e, "job = 'Pipe fitting'").await;
    f.correct(e, &act, "APPOINT", json!({"to_position_kind_id": ids[4]}))
        .await;
    let (_, role, _, job, _) = f.head(e).await;
    assert_eq!((role, job.as_deref()), (Some(ids[4]), Some("Pipe fitting")));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_title_put_right_since_stays(pool: PgPool) {
    let f = fixture(pool).await;
    // In words. An act that names no title carries the present one along.
    for (kind, to) in [
        ("PROMOTE", json!({"to_position": "Lead"})),
        ("APPOINT", json!({"to_job": "Welding"})),
    ] {
        let e = f.employee(None).await;
        let act = f.acted(e, kind, to.clone()).await;
        f.put_right(e, "position = 'Principal'").await;
        f.rescind(e, &act).await;
        assert_eq!(f.title(e).await.0.as_deref(), Some("Principal"), "{kind}");
    }
    // Put right on the record first, then in the history: the act left the title before it.
    let e = f.employee(None).await;
    let act = f.acted(e, "PROMOTE", json!({"to_position": "Lead"})).await;
    f.put_right(e, "position = 'Principal'").await;
    let to = json!({"to_position": "Principal"});
    let corrected = f.correct(e, &act, "PROMOTE", to).await;
    assert_eq!(corrected["from_position"], act["from_position"]);
    assert_eq!(f.title(e).await.0.as_deref(), Some("Principal"));

    // From the catalog, where an entry's words may change.
    let mut titles = Vec::new();
    for label in ["Before", "Promoted", "Newer"] {
        titles.push((label, f.entry("TITLE", label, None).await));
    }
    let words = |n: usize| {
        let (label, id): (&str, Uuid) = titles[n];
        format!("position = '{label}', job_title_id = '{id}'")
    };
    let e = f.employee(None).await;
    f.put_right(e, &words(0)).await;
    for (since, left) in [("position = 'Renamed'".to_owned(), 0), (words(2), 2)] {
        let to = json!({"to_job_title_id": titles[1].1});
        let act = f.acted(e, "PROMOTE", to).await;
        f.put_right(e, &since).await;
        f.rescind(e, &act).await;
        let (label, id) = titles[left];
        assert_eq!(
            f.title(e).await,
            (Some(label.to_owned()), Some(id)),
            "{since}"
        );
    }
}
