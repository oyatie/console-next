// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn rehire_and_replay_hide_namesakes_outside_the_directory_grant(pool: PgPool) {
    let mut w = world(pool).await;
    let entity = w.le_a.clone();
    let hr = w.holder("LEGAL_ENTITY", Some(&entity)).await;
    let person = format!("/api/v1/employees/{}", w.a2);
    let (status, current) = hr.call("GET", &person, None).await;
    assert_eq!(status, StatusCode::OK, "{current}");
    let hire_date =
        (console_hr_adapter_postgres::clock::today_kst() + time::Duration::days(1)).to_string();
    let mut namesake = employee_body("B-102", &w.branch_b, &w.dept_b);
    namesake["name"] = current["employee"]["name"].clone();
    namesake["hire_date"] = json!(hire_date);
    namesake["phone"] = json!("010-2345-6789");
    let hidden = w.ok("POST", "/api/v1/employees", namesake).await;

    sqlx::query("UPDATE employees SET employment_status = 'EXITED', exit_date = hire_date WHERE id = $1::uuid")
        .bind(&w.a2).execute(&w.pool).await.unwrap();
    let rehire = json!({
        "hire_date": hire_date, "employment_type": "REGULAR", "org_unit_id": w.dept_y,
        "position": "Staff", "idempotency_key": Uuid::new_v4()
    });
    for expected in [StatusCode::CREATED, StatusCode::OK] {
        let (status, detail) = hr
            .call("POST", &format!("{person}/rehire"), Some(rehire.clone()))
            .await;
        assert_eq!(status, expected, "{detail}");
        assert!(
            detail["warnings"]
                .as_array()
                .into_iter()
                .flatten()
                .all(|w| w["code"] != "same_name_same_hire_date"),
            "{detail}"
        );
    }
    let (status, visible) = w.ops.call("GET", &person, None).await;
    assert_eq!(status, StatusCode::OK, "{visible}");
    assert_eq!(
        visible["warnings"][0]["matches"][0]["id"],
        hidden["employee"]["id"]
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_duplicate_candidate_outside_the_grant_is_as_if_absent(pool: PgPool) {
    let mut w = world(pool).await;
    let entity = w.le_a.clone();
    let hr = w.holder("LEGAL_ENTITY", Some(&entity)).await;
    let (status, b1) = w
        .ops
        .call("GET", &format!("/api/v1/employees/{}", w.b1), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{b1}");
    let (status, b_unit) = w
        .ops
        .call("GET", &format!("/api/v1/org-units/{}", w.dept_b), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{b_unit}");
    // Whole JSON strings: the namesake's name embeds B's employee number.
    let secrets = [
        json!(w.b1).to_string(),
        b1["employee"]["employee_number"].to_string(),
        b_unit["name"].to_string(),
    ];
    // Same name and phone as B's person: a candidate only for someone who may read B.
    let namesake = |number: &str| {
        let mut body = employee_body(number, &w.branch_a, &w.dept_x);
        body["name"] = b1["employee"]["name"].clone();
        body
    };
    let (status, made) = hr
        .call("POST", "/api/v1/employees", Some(namesake("A-201")))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    for secret in &secrets {
        assert!(
            !made.to_string().contains(secret.as_str()),
            "{secret}: {made}"
        );
    }
    let a3 = made["employee"]["id"].as_str().unwrap().to_owned();

    // With one namesake inside the grant, the refusal names that one alone.
    let (status, refused) = hr
        .call("POST", "/api/v1/employees", Some(namesake("A-202")))
        .await;
    assert_eq!(
        (status, code(&refused)),
        (StatusCode::CONFLICT, "duplicate_candidate"),
        "{refused}"
    );
    let listed: Vec<&str> = refused["error"]["refusals"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["employee_id"].as_str().unwrap())
        .collect();
    assert_eq!(listed, vec![a3.as_str()], "{refused}");
    for secret in &secrets {
        assert!(
            !refused.to_string().contains(secret.as_str()),
            "{secret}: {refused}"
        );
    }

    // Naming B's person in the override reads as naming a stranger.
    let mut answers = Vec::new();
    for (number, other) in [
        ("A-203", w.b1.clone()),
        ("A-204", Uuid::new_v4().to_string()),
    ] {
        let mut body = namesake(number);
        body["duplicate_override"] = json!({
            "candidate_ids": [a3, other], "reason_code": "OTHER", "note": "a different person",
        });
        let (status, answer) = hr.call("POST", "/api/v1/employees", Some(body)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{answer}");
        answers.push(world::opaque(answer));
    }
    assert_eq!(answers[0], answers[1], "no existence leak");
    let mut admitted = namesake("A-205");
    admitted["duplicate_override"] = json!({
        "candidate_ids": [a3], "reason_code": "OTHER", "note": "a different person",
    });
    let (status, made) = hr.call("POST", "/api/v1/employees", Some(admitted)).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");

    // B's employee number stays taken, and its holder unnamed.
    let mut held = namesake("A-206");
    held["employee_number"] = b1["employee"]["employee_number"].clone();
    held["idempotency_key"] = json!("tb-held-number");
    let (status, taken) = hr
        .call("POST", "/api/v1/employees", Some(held.clone()))
        .await;
    assert_eq!(
        (status, code(&taken)),
        (StatusCode::CONFLICT, "employee_number_taken"),
        "{taken}"
    );
    assert_eq!(
        taken["error"]["refusals"],
        json!([{ "holder": {} }]),
        "{taken}"
    );
    held["idempotency_key"] = json!("tb-held-number-ops");
    let (status, named) = w.ops.call("POST", "/api/v1/employees", Some(held)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{named}");
    assert_eq!(named["error"]["refusals"][0]["holder"]["id"], w.b1.as_str());

    // Ops, who reads both entities, still meets B's person.
    let mut ops_body = employee_body("B-201", &w.branch_b, &w.dept_b);
    ops_body["name"] = b1["employee"]["name"].clone();
    let (status, refused) = w
        .ops
        .call("POST", "/api/v1/employees", Some(ops_body))
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert!(
        refused["error"]["refusals"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["employee_id"] == w.b1.as_str()),
        "{refused}"
    );
}
