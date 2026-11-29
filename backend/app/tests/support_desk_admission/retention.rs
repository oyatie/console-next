// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_kernel_core::UserId;

async fn policy(pool: &PgPool, org: Uuid, reviewer: UserId, key: &str, value: Value) {
    sqlx::query("INSERT INTO tenant_setting_overrides(org_id,key,value,set_by,reason_code,effective_from) VALUES($1,$2,$3,$4,'support_policy_review',clock_timestamp())")
        .bind(org).bind(key).bind(value).bind(reviewer.as_uuid()).execute(pool).await.unwrap();
}

pub(super) async fn verify(
    pool: &PgPool,
    org: Uuid,
    reviewer: UserId,
    manager: &Caller,
    member: &Caller,
    outsider: &Caller,
    path: &str,
) {
    let id = Uuid::parse_str(path.rsplit('/').next().unwrap()).unwrap();
    let lifecycle = format!("/api/v1/lifecycles/support_ticket/{id}");
    let transition = format!("{lifecycle}/transition");
    let hold = format!("{lifecycle}/hold");
    let plan = |state: &str| json!({"toState":state,"reason":"Approved customer service retention disposition"});
    let ok = StatusCode::OK;
    let conflict = StatusCode::CONFLICT;
    call(member, "GET", &lifecycle, None, StatusCode::FORBIDDEN).await;
    call(outsider, "GET", &lifecycle, None, StatusCode::NOT_FOUND).await;
    let open = call(manager, "GET", &lifecycle, None, ok).await;
    assert_eq!(open["supportRetention"]["status"], "UNCONFIGURED");
    assert_eq!(open["availableTransitions"], json!([]));
    call(
        manager,
        "POST",
        &transition,
        Some(plan("disposed")),
        conflict,
    )
    .await;
    for (key, value) in [
        ("retention.support.trigger", json!("SUPPORT_RESOLVED")),
        ("retention.support.days", json!(0)),
        (
            "retention.support.disposition",
            json!("SUPPORT_REDACT_CONTACT"),
        ),
    ] {
        policy(pool, org, reviewer, key, value).await;
    }
    sqlx::query("INSERT INTO tenant_setting_overrides(org_id,key,value,set_by,reason_code,effective_from)
                 VALUES($1,'retention.support.days','90',$2,'future_support_review',clock_timestamp()+interval '30 days')")
        .bind(org).bind(reviewer.as_uuid()).execute(pool).await.unwrap();
    let open = call(manager, "GET", &lifecycle, None, ok).await;
    assert_eq!(open["supportRetention"]["status"], "AWAITING_EVENT");
    call(
        manager,
        "POST",
        &format!("{path}/transition"),
        Some(json!({"to_status":"RESOLVED"})),
        ok,
    )
    .await;
    let resolved = call(manager, "GET", &lifecycle, None, ok).await;
    assert_eq!(
        resolved["supportRetention"]["status"], "ELIGIBLE",
        "the tenant selected resolution as the trigger"
    );
    call(
        manager,
        "POST",
        &format!("{path}/transition"),
        Some(json!({"to_status":"CLOSED"})),
        ok,
    )
    .await;
    let cached:i64=sqlx::query_scalar("SELECT count(*) FROM command_outcomes WHERE org_id=$1 AND result IS NOT NULL AND support_command_ticket(command,result,touched)=$2").bind(org).bind(id).fetch_one(pool).await.unwrap();
    assert!(
        cached > 0,
        "normal support mutations retained a replay until disposition"
    );
    let eligible = call(manager, "GET", &lifecycle, None, ok).await;
    assert_eq!(
        eligible["availableTransitions"],
        json!(["contact_redacted"])
    );
    call(
        manager,
        "POST",
        &hold,
        Some(json!({"legalHold":true,"expectedUpdatedAt":eligible["updatedAt"]})),
        ok,
    )
    .await;
    assert_eq!(
        call(manager, "GET", &lifecycle, None, ok).await["supportRetention"]["status"],
        "ON_HOLD"
    );
    let delete_held=sqlx::query("DELETE FROM object_lifecycles WHERE org_id=$1 AND object_type='support_ticket' AND object_id=$2")
        .bind(org).bind(id).execute(pool).await.unwrap_err();
    assert_eq!(
        delete_held.as_database_error().unwrap().code().as_deref(),
        Some("23514")
    );
    call(
        manager,
        "POST",
        &transition,
        Some(plan("contact_redacted")),
        conflict,
    )
    .await;
    call(
        manager,
        "POST",
        &hold,
        Some(json!({"legalHold":false,"retentionUntil":"2099-12-31"})),
        ok,
    )
    .await;
    call(
        manager,
        "POST",
        &transition,
        Some(plan("contact_redacted")),
        conflict,
    )
    .await;
    call(manager, "POST", &hold, Some(json!({"legalHold":false})), ok).await;
    let (first, second) = tokio::join!(
        manager.call("POST", &transition, Some(plan("contact_redacted"))),
        manager.call("POST", &transition, Some(plan("contact_redacted"))),
    );
    let statuses = [first.0, second.0];
    assert_eq!(statuses.iter().filter(|s| s.is_success()).count(), 1);
    assert_eq!(statuses.iter().filter(|s| s.is_client_error()).count(), 1);
    let remaining:i64=sqlx::query_scalar("SELECT count(*) FROM command_outcomes WHERE org_id=$1 AND result IS NOT NULL AND support_command_ticket(command,result,touched)=$2").bind(org).bind(id).fetch_one(pool).await.unwrap();
    assert_eq!(
        remaining, 0,
        "generic command results must not retain disposed ticket data"
    );
    let contact: (String, String, String) = sqlx::query_as(
        "SELECT requester_name,requester_contact,body FROM support_tickets WHERE id=$1",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(
        (contact.0.as_str(), contact.1.as_str()),
        ("[redacted]", "[redacted]")
    );
    assert_ne!(contact.2, "[redacted]");
    let legacy_contact = sqlx::query(
        "UPDATE support_tickets SET requester_name='restored' WHERE org_id=$1 AND id=$2",
    )
    .bind(org)
    .bind(id)
    .execute(pool)
    .await
    .unwrap_err();
    assert_eq!(
        legacy_contact
            .as_database_error()
            .unwrap()
            .code()
            .as_deref(),
        Some("55000")
    );
    policy(
        pool,
        org,
        reviewer,
        "retention.support.disposition",
        json!("SUPPORT_REDACT_CONTENT"),
    )
    .await;
    call(
        manager,
        "POST",
        &transition,
        Some(plan("content_redacted")),
        ok,
    )
    .await;
    let staff = call(manager, "GET", path, None, ok).await;
    assert_eq!(staff["body"], "[redacted]");
    assert_eq!(staff["content_disposed"], true);
    assert!(
        staff["comments"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["can_correct"] != true)
    );
    assert!(
        staff["comments"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["body"] == "[redacted]")
    );
    // Previous binaries can still submit SQL without the current application's read-only guard.
    let old_writer = sqlx::query("INSERT INTO support_ticket_comments(org_id,ticket_id,author_user_id,body,is_internal_note) VALUES($1,$2,$3,'replacement',true)")
        .bind(org).bind(id).bind(reviewer.as_uuid()).execute(pool).await.unwrap_err();
    assert_eq!(
        old_writer.as_database_error().unwrap().code().as_deref(),
        Some("55000")
    );
    let old_link_write = sqlx::query(
        "UPDATE support_tickets SET requester_contact='replacement' WHERE org_id=$1 AND id=$2",
    )
    .bind(org)
    .bind(id)
    .execute(pool)
    .await
    .unwrap_err();
    assert_eq!(
        old_link_write
            .as_database_error()
            .unwrap()
            .code()
            .as_deref(),
        Some("55000")
    );
    let history = call(
        manager,
        "GET",
        &format!("{path}/revision-history"),
        None,
        ok,
    )
    .await;
    assert!(
        history["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["reason"] == "[redacted]")
    );
    assert!(
        staff["acceptances"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["accepted_by"] == "[redacted]" && r["note"].is_null())
    );
    call(
        manager,
        "POST",
        &format!("{path}/comments"),
        Some(json!({"body":"new text","is_internal_note":true})),
        conflict,
    )
    .await;
    policy(
        pool,
        org,
        reviewer,
        "retention.support.disposition",
        json!("SUPPORT_ERASE_TICKET"),
    )
    .await;
    call(manager, "POST", &transition, Some(plan("disposed")), ok).await;
    call(manager, "GET", path, None, StatusCode::NOT_FOUND).await;
    let receipt = call(manager, "GET", &lifecycle, None, ok).await;
    assert_eq!(receipt["supportRetention"]["status"], "APPLIED");
    assert_eq!(
        receipt["supportRetention"]["appliedDisposition"],
        "SUPPORT_ERASE_TICKET"
    );
    assert!(receipt["supportRetention"]["appliedAt"].is_string());
    assert_eq!(receipt["supportRetention"]["days"], 0);
    let count:i64=sqlx::query_scalar("SELECT count(*) FROM support_disposition_receipts WHERE org_id=$1 AND ticket_id=$2 AND cardinality(policy_versions)=3").bind(org).bind(id).fetch_one(pool).await.unwrap();
    assert_eq!(count, 3);
}
