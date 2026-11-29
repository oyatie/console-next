// SPDX-License-Identifier: LicenseRef-Proprietary
#![cfg(feature = "polls")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#[path = "support/http.rs"]
mod http;
use ::http::StatusCode;
use serde_json::json;
use sqlx::PgPool;

const POLLS: &str = "/api/v1/collaboration/polls";

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn enrolled_ballots_preserve_choices_and_eligibility_across_edits_votes_and_close(
    pool: PgPool,
) {
    let (org, admin) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    let member = http::add_user(&pool, org, &["MEMBER"]).await;
    let author = http::ctx(&pool, org, admin, &["SUPER_ADMIN"], None).await;
    let voter = http::ctx(&pool, org, member, &["MEMBER"], None).await;
    assert_eq!(
        author.call("GET", POLLS, None).await.0,
        StatusCode::FORBIDDEN
    );
    sqlx::query("INSERT INTO tenant_module_enrollments(org_id,module_key,enabled,change_ref) VALUES($1,'polls',true,'test-enrollment')")
        .bind(org).execute(&pool).await.unwrap();
    let input = json!({"target_scope_type":"TENANT","status":"DRAFT","title":"Rota","question":"Which shift?",
        "anonymity":"ANONYMOUS","options":["Day","Night"]});
    assert_eq!(
        voter.call("POST", POLLS, Some(input.clone())).await.0,
        StatusCode::FORBIDDEN
    );
    let (code, draft) = author.call("POST", POLLS, Some(input)).await;
    assert_eq!(code, StatusCode::OK, "{draft}");
    let id = draft["id"].as_str().unwrap();
    let path = format!("{POLLS}/{id}");
    let transition = format!("{path}/status");
    let history = format!("{path}/history");
    assert_eq!(
        voter
            .call("GET", &format!("{POLLS}?status=DRAFT"), None)
            .await
            .1["items"],
        json!([])
    );
    assert_eq!(
        voter.call("GET", &history, None).await.0,
        StatusCode::NOT_FOUND
    );
    let (code,edited)=author.call("PUT",&format!("{path}/draft"),Some(json!({
        "expected_updated_at":draft["updated_at"],"title":"Shift selection","question":"Choose one?",
        "options":["Morning","Evening"],"anonymity":"ANONYMOUS","allow_multiple":false}))).await;
    assert_eq!(code, StatusCode::OK, "{edited}");
    assert_eq!(edited["options"][0]["label"], "Morning");
    assert_eq!(
        author
            .call(
                "POST",
                &transition,
                Some(json!({"status":"OPEN","expected_updated_at":draft["updated_at"]}))
            )
            .await
            .0,
        StatusCode::CONFLICT
    );
    let (code, opened) = author
        .call(
            "POST",
            &transition,
            Some(json!({"status":"OPEN","expected_updated_at":edited["updated_at"]})),
        )
        .await;
    assert_eq!(code, StatusCode::OK, "{opened}");
    let vote = format!("{path}/vote");
    assert_ne!(
        voter
            .call(
                "POST",
                &vote,
                Some(json!({"selected_option_ids":[draft["options"][0]["id"]]}))
            )
            .await
            .0,
        StatusCode::OK
    );
    let ballot = json!({"selected_option_ids":[opened["options"][0]["id"]]});
    let mobile_vote = format!("/api/v1/mobile/collaboration/polls/{id}/vote");
    let (code, refusal) = voter.call("POST", &mobile_vote, Some(ballot.clone())).await;
    assert_eq!(code, StatusCode::PRECONDITION_REQUIRED, "{refusal}");
    assert_eq!(refusal["error"]["code"], "passkey_step_up_required");
    let (code, voted) = voter.call("POST", &vote, Some(ballot.clone())).await;
    assert_eq!(code, StatusCode::OK, "{voted}");
    assert_eq!(voted["vote_count"], 1);
    assert_eq!(
        voter.call("POST", &vote, Some(ballot.clone())).await.1["vote_count"],
        1
    );
    assert_eq!(
        voter
            .call(
                "POST",
                &transition,
                Some(json!({"status":"CLOSED","expected_updated_at":opened["updated_at"]}))
            )
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let (code, closed) = author
        .call(
            "POST",
            &transition,
            Some(json!({"status":"CLOSED","expected_updated_at":opened["updated_at"]})),
        )
        .await;
    assert_eq!(code, StatusCode::OK, "{closed}");
    assert_ne!(
        voter.call("POST", &vote, Some(ballot)).await.0,
        StatusCode::OK
    );
    let (code, events) = voter.call("GET", &history, None).await;
    assert_eq!(code, StatusCode::OK, "{events}");
    assert!(events["items"].as_array().unwrap().iter().all(|e| {
        !["collaboration.poll.vote", "collaboration.poll.revise"]
            .contains(&e["action"].as_str().unwrap())
    }));
    assert_eq!(
        author
            .call(
                "POST",
                &transition,
                Some(json!({"status":"ARCHIVED","expected_updated_at":closed["updated_at"]}))
            )
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        voter
            .call("GET", &format!("{POLLS}?status=ARCHIVED"), None)
            .await
            .1["items"][0]["vote_count"],
        1
    );
}
