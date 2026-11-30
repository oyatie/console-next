// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

/// A cycle reader enrolled as a subject reads their own subject only as its
/// reviewer does: the goals and their own review, never their manager's review
/// or the calibration. The rule covers another record of the same person and
/// the body a goal edit returns, and nobody calibrates their own evaluation.
/// The reader still reads every other subject in full.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_reader_reads_their_own_subject_only_as_its_reviewer(pool: PgPool) {
    let f = Fixture::new(&pool).await;
    let router = f.router(&pool).await;
    // The admin reads every cycle and is linked to the second employee; a rehire is the same person.
    let rehire = seed_employee(&pool, OrgId::one(), "Rehired Reader", "Quality", 9).await;
    same_person(&pool, f.employee_b, rehire, f.admin_id).await;
    let cycle = json!({"name": "Own record", "kind": "REGULAR", "period_label": "2026-Q4", "due_date": "2026-12-31"});
    let (_, cycle) = send(&router, "POST", CYCLES, Some(&f.admin), Some(cycle)).await;
    let cycle_id = cycle["id"].as_str().unwrap().to_owned();
    let goals = json!({"goals": [{"title": "Own record", "metric_kind": "KPI", "target_label": "Done", "weight_pct": 100}]});
    let mut ids = Vec::new();
    for employee in [f.employee_a, f.employee_b, rehire] {
        let enrol =
            json!({"cycle_id": cycle_id, "employee_id": employee, "manager_user_id": f.manager_id});
        let (status, subject) = send(&router, "POST", SUBJECTS, Some(&f.admin), Some(enrol)).await;
        assert_eq!(status, StatusCode::CREATED, "{subject}");
        let id = subject["id"].as_str().unwrap().to_owned();
        let goals_path = format!("{SUBJECTS}/{id}/goals");
        let (status, body) = send(
            &router,
            "PUT",
            &goals_path,
            Some(&f.manager),
            Some(goals.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        ids.push(id);
    }
    let open = format!("{CYCLES}/{cycle_id}/open");
    let (status, body) = send(&router, "POST", &open, Some(&f.admin), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let review = json!({"grade": "B", "note": "Manager basis", "evidence_links": [{"object_kind": "KPI", "object_ref": "KPI-7", "label": "Quarter KPI"}]});
    for id in &ids {
        let path = format!("{SUBJECTS}/{id}/reviews/manager");
        let (status, body) = send(
            &router,
            "PUT",
            &path,
            Some(&f.manager),
            Some(review.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let (status, body) = send(
            &router,
            "POST",
            &format!("{path}/submit"),
            Some(&f.manager),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let (other, own, rehired) = (&ids[0], &ids[1], &ids[2]);
    let own_review = format!("{SUBJECTS}/{own}/reviews/self");
    let draft = json!({"grade": "A", "evidence_links": []});
    let (status, body) = send(&router, "PUT", &own_review, Some(&f.admin), Some(draft)).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    for (id, kinds) in [
        (own, vec!["SELF"]),
        (rehired, vec![]),
        (other, vec!["MANAGER"]),
    ] {
        let (status, view) = send(
            &router,
            "GET",
            &format!("{SUBJECTS}/{id}"),
            Some(&f.admin),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{view}");
        assert_eq!(review_kinds(&view), kinds, "{view}");
        assert_eq!(view["goals"].as_array().unwrap().len(), 1, "{view}");
    }
    let (status, edited) = send(
        &router,
        "PUT",
        &format!("{SUBJECTS}/{own}/goals"),
        Some(&f.admin),
        Some(goals),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    assert_eq!(
        review_kinds(&edited),
        ["SELF"],
        "a goal edit hands back no more: {edited}"
    );

    let calibration = format!("{CYCLES}/{cycle_id}/start-calibration");
    let (status, body) = send(&router, "POST", &calibration, Some(&f.admin), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let adjusted = json!({"final_grade": "A", "reason": "Cross-team adjustment"});
    let calibrate = |id: &str| format!("{SUBJECTS}/{id}/calibrate");
    let (status, body) = send(
        &router,
        "POST",
        &calibrate(own),
        Some(&f.admin2),
        Some(adjusted.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, view) = send(
        &router,
        "GET",
        &format!("{SUBJECTS}/{own}"),
        Some(&f.admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{view}");
    for field in [
        "calibrated_grade",
        "calibration_reason",
        "calibrated_by",
        "calibrated_at",
    ] {
        assert!(
            view[field].is_null(),
            "the reader reads their own {field}: {view}"
        );
    }
    let (status, body) = send(
        &router,
        "POST",
        &calibrate(other),
        Some(&f.admin),
        Some(adjusted.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let unchanged = json!({"final_grade": "B"});
    for (id, body) in [(own, adjusted), (rehired, unchanged)] {
        let (status, refused) =
            send(&router, "POST", &calibrate(id), Some(&f.admin), Some(body)).await;
        assert_eq!(
            status,
            StatusCode::CONFLICT,
            "nobody calibrates themselves: {refused}"
        );
    }
    let calibrated: Vec<(Option<Uuid>, Option<String>)> = sqlx::query_as(
        "SELECT calibrated_by, calibrated_grade FROM evaluation_subjects WHERE id = ANY($1) ORDER BY array_position($1, id)",
    )
    .bind([own, rehired].map(|id| Uuid::parse_str(id).unwrap()).to_vec())
    .fetch_all(&pool)
    .await
    .unwrap();
    let second = Some(*f.admin2_id.as_uuid());
    assert_eq!(calibrated, [(second, Some("A".to_owned())), (None, None)]);
}

/// Bind `rehire` to the person `employee` is bound to: two records of one person.
async fn same_person(pool: &PgPool, employee: Uuid, rehire: Uuid, actor: UserId) {
    let org = *OrgId::one().as_uuid();
    let person: Uuid = sqlx::query_scalar("SELECT console_bind_employee_person($1, $2, NULL)")
        .bind(org)
        .bind(employee)
        .fetch_one(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO employee_person_bindings (org_id, employee_id, person_id, actor_id, payload_digest) \
         VALUES ($1, $2, $3, $4, decode(repeat('00', 32), 'hex'))",
    )
    .bind(org)
    .bind(rehire)
    .bind(person)
    .bind(actor.as_uuid())
    .execute(pool)
    .await
    .unwrap();
}
