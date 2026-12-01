// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

pub(super) async fn verify(
    pool: &PgPool,
    manager: &Caller,
    member: &Caller,
    outsider: &Caller,
    coworker: &Caller,
    path: &str,
) {
    let ok = StatusCode::OK;
    let conflict = StatusCode::CONFLICT;
    let current = call(manager, "GET", path, None, ok).await;
    let history = format!("{path}/revision-history");
    let classify = format!("{path}/classification");
    let classify_body = json!({"expected_updated_at":current["ticket"]["updated_at"],"category":"COMPLAINT","priority":"URGENT","reason":"Safety follow-up"});
    call(
        member,
        "POST",
        &classify,
        Some(classify_body.clone()),
        StatusCode::FORBIDDEN,
    )
    .await;
    call(
        outsider,
        "POST",
        &classify,
        Some(classify_body.clone()),
        StatusCode::NOT_FOUND,
    )
    .await;
    let changed = call(manager, "POST", &classify, Some(classify_body.clone()), ok).await;
    assert_eq!(changed["ticket"]["category"], "COMPLAINT");
    assert_eq!(changed["ticket"]["priority"], "URGENT");
    assert_eq!(changed["ticket"]["title"], current["ticket"]["title"]);
    assert_eq!(changed["body"], current["body"]);
    assert_ne!(changed["ticket"]["due_at"], current["ticket"]["due_at"]);
    call(manager, "POST", &classify, Some(classify_body), conflict).await;
    let comments = changed["comments"].as_array().unwrap();
    let note = comments
        .iter()
        .find(|c| c["body"] == "Hardware under warranty")
        .unwrap();
    let acceptance = comments
        .iter()
        .find(|c| c["body"] == "Still audible")
        .unwrap();
    assert_eq!(note["can_correct"], true);
    assert_eq!(acceptance["can_correct"], false);
    let note_id = note["id"].as_str().unwrap();
    let endpoint = format!("{path}/comments/{note_id}/corrections");
    let evidence_endpoint = format!(
        "{path}/comments/{}/corrections",
        acceptance["id"].as_str().unwrap()
    );
    let correction = json!({"expected_revision":0,"body":"Warranty checked with vendor","reason":"Supplier confirmation"});
    call(
        manager,
        "POST",
        &evidence_endpoint,
        Some(correction.clone()),
        StatusCode::FORBIDDEN,
    )
    .await;
    call(
        coworker,
        "POST",
        &endpoint,
        Some(correction.clone()),
        StatusCode::FORBIDDEN,
    )
    .await;
    call(outsider, "GET", &history, None, StatusCode::NOT_FOUND).await;
    call(member, "GET", &history, None, StatusCode::FORBIDDEN).await;
    let (one, two) = tokio::join!(
        manager.call("POST", &endpoint, Some(correction.clone())),
        manager.call("POST", &endpoint, Some(correction))
    );
    let mut codes = [one.0, two.0];
    codes.sort();
    assert_eq!(codes, [ok, conflict], "{one:?} {two:?}");
    let original: String =
        sqlx::query_scalar("SELECT body FROM support_ticket_comments WHERE id=$1")
            .bind(Uuid::parse_str(note_id).unwrap())
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(original, "Hardware under warranty");
    let updated = call(manager, "GET", path, None, ok).await;
    let effective = updated["comments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == note["id"])
        .unwrap();
    assert_eq!(effective["body"], "Warranty checked with vendor");
    assert_eq!(effective["revision"], 1);
    assert_eq!(effective["is_internal_note"], true);
    let second = json!({"expected_revision":1,"body":"Vendor supplied warranty letter","reason":"Written confirmation"});
    call(manager, "POST", &endpoint, Some(second), ok).await;
    let rows = call(manager, "GET", &history, None, ok).await;
    assert_eq!(rows["items"].as_array().unwrap().len(), 3);
    assert_eq!(
        rows["items"][0]["original_body"],
        "Warranty checked with vendor"
    );
    assert_eq!(
        rows["items"][0]["corrected_body"],
        "Vendor supplied warranty letter"
    );
    assert_eq!(rows["items"][1]["original_body"], original);
    assert_eq!(rows["items"][2]["old_priority"], "HIGH");
    assert_eq!(rows["items"][2]["new_priority"], "URGENT");
    assert_eq!(rows["items"][2]["reason"], "Safety follow-up");
    let snapshot_leak: bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM audit_events WHERE action IN ('support.ticket.reclassify','support.comment.correct') AND (COALESCE(before_snap::text,'')||COALESCE(after_snap::text,'')) LIKE '%Vendor%')")
        .fetch_one(pool).await.unwrap();
    assert!(!snapshot_leak);
    for table in [
        "support_ticket_classifications",
        "support_comment_corrections",
    ] {
        let (write,amend,erase):(bool,bool,bool)=sqlx::query_as("SELECT has_table_privilege('console_rt',$1,'INSERT'),has_table_privilege('console_rt',$1,'UPDATE'),has_table_privilege('console_rt',$1,'DELETE')")
            .bind(table).fetch_one(pool).await.unwrap();
        assert!(write && !amend && !erase);
    }
}
