// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn correcting_engagement_evidence_keeps_originals_and_rejects_competing_revisions(
    pool: PgPool,
) {
    let fixture = seed_fixture(&pool).await;
    let keys = keys();
    let token = bearer(&pool, &keys, fixture.requester, fixture.org).await;
    let service = build_router(app_state(runtime_role_pool(&pool).await, &keys));
    let post = async |path: &str, body: Value| {
        send(service.clone(), "POST", path, Some(&token), Some(body)).await
    };
    let root = "/api/v1/consulting/engagements";
    let result=post(root,json!({"customerId":fixture.customer,"title":"Customer operations","idempotencyKey":"source-correction"})).await;
    assert_eq!(result.status, StatusCode::CREATED, "{}", result.json);
    let record = format!("{root}/{}", result.json["id"].as_str().unwrap());
    let diagnoses = format!("{record}/diagnostics");
    let findings = format!("{record}/findings");
    let first = post(&diagnoses, json!({"summary":"Preliminary diagnosis"})).await;
    let old = first.json["id"].clone();
    let finding = post(
        &findings,
        json!({"diagnosticId":old,"statement":"Initial finding","evidenceId":fixture.evidence}),
    )
    .await
    .json;
    let correction = json!({"supersedesId":old,"correctionReason":"Source document reviewed","summary":"Reviewed diagnosis"});
    let invalid = post(
        &diagnoses,
        json!({"supersedesId":old,"summary":"No reason"}),
    )
    .await;
    assert_eq!(
        invalid.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        invalid.json
    );
    let foreign=post(&diagnoses,json!({"supersedesId":fixture.other_org_engagement,"correctionReason":"Wrong record","summary":"Another case"})).await;
    assert_eq!(foreign.status, StatusCode::CONFLICT, "{}", foreign.json);
    let (a, b) = tokio::join!(
        post(&diagnoses, correction.clone()),
        post(&diagnoses, correction.clone())
    );
    let (applied, conflict) = if a.status == StatusCode::CREATED {
        (a, b)
    } else {
        (b, a)
    };
    assert_eq!(applied.status, StatusCode::CREATED, "{}", applied.json);
    assert_eq!(conflict.status, StatusCode::CONFLICT, "{}", conflict.json);
    assert_eq!(applied.json["supersedes_id"], old);
    let stale = post(
        &findings,
        json!({"diagnosticId":old,"statement":"Outdated link","evidenceId":fixture.evidence}),
    )
    .await;
    assert_eq!(stale.status, StatusCode::CONFLICT, "{}", stale.json);
    let revised=post(&findings,json!({"supersedesId":finding["id"],"correctionReason":"New diagnosis","diagnosticId":applied.json["id"],"statement":"Updated finding","evidenceId":fixture.evidence})).await;
    assert_eq!(revised.status, StatusCode::CREATED, "{}", revised.json);
    let detail = send(service.clone(), "GET", &record, Some(&token), None)
        .await
        .json;
    assert_eq!(detail["diagnostics"].as_array().unwrap().len(), 2);
    assert_eq!(detail["findings"].as_array().unwrap().len(), 2);
    assert_eq!(detail["version"], 3);
    assert_eq!(detail["findings"][0]["diagnostic_id"], old);
    assert_eq!(detail["findings"][1]["correction_reason"], "New diagnosis");
    let history = send(
        service.clone(),
        "GET",
        &format!("{record}/history"),
        Some(&token),
        None,
    )
    .await
    .json;
    assert!(
        history
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["event_type"] == "diagnostic.corrected"
                && e["payload"]["supersedes_id"] == old)
    );
}
