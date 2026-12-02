// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a sync batch may carry, and the form its operations are stored in.
use super::*;

// An over-large /sync batch is rejected (422) before any allocation/replay so a
// single principal cannot monopolize a pooled DB connection.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn oversized_sync_batch_is_rejected(pool: PgPool) {
    console_platform_request_context::scope_org(console_kernel_core::OrgId::one(), async move {
        let h = harness(pool).await;
        let operations: Vec<Value> = (0..201)
            .map(|i| {
                json!({
                    "request_id": format!("op-{i}"),
                    "operation": "WORK_ORDER_START",
                    "created_at": created_at_value(datetime!(2026-06-12 09:00:00 UTC)),
                    "payload": { "work_order_id": h.work_order_id }
                })
            })
            .collect();
        let resp = post_sync(
            h.service.clone(),
            &h.token,
            json!({ "sync_id": "sync-big", "operations": operations }),
        )
        .await;
        assert_eq!(
            resp.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{:?}",
            resp.json
        );
        assert!(
            resp.json["error"]["message"]
                .as_str()
                .unwrap_or_default()
                .contains("maximum of 200"),
            "{:?}",
            resp.json
        );

        // Nothing was replayed: no sync rows were created for the oversized batch.
        let synced: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM offline_sync_requests WHERE sync_id = 'sync-big'",
        )
        .fetch_one(&h.pool)
        .await
        .unwrap();
        assert_eq!(synced, 0);
    })
    .await;
}

// A payload nested past the parser's depth limit refuses the whole batch before any
// operation is claimed, as it did when the body was decoded into values.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_payload_past_the_depth_limit_refuses_the_batch_before_any_claim(pool: PgPool) {
    console_platform_request_context::scope_org(console_kernel_core::OrgId::one(), async move {
        let h = harness(pool).await;
        let mut nested = json!([]);
        for _ in 0..200 {
            nested = Value::Array(vec![nested]);
        }
        let operation = |request_id: &str, payload: Value| {
            json!({
                "request_id": request_id,
                "operation": "WORK_ORDER_START",
                "created_at": created_at_value(datetime!(2026-06-12 09:00:00 UTC)),
                "payload": payload
            })
        };
        let refused = post_sync(
            h.service.clone(),
            &h.token,
            json!({ "sync_id": "sync-deep", "operations": [
                operation("op-1", json!({ "work_order_id": h.work_order_id })),
                operation("op-2", nested),
            ] }),
        )
        .await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{:?}", refused.json);
        let claims: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM offline_sync_requests")
            .fetch_one(&h.pool)
            .await
            .unwrap();
        assert_eq!(claims, 0, "no operation of a refused batch is claimed");
        let started: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM work_order_status_history WHERE work_order_id = $1 AND action = 'work_order.start'",
        )
        .bind(h.work_order_id)
        .fetch_one(&h.pool)
        .await
        .unwrap();
        assert_eq!(started, 0, "no operation of a refused batch is applied");
    })
    .await;
}

// A claim stores the envelope its hash was taken over, in the form earlier claims used.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_claim_stores_the_envelope_its_hash_covers(pool: PgPool) {
    console_platform_request_context::scope_org(console_kernel_core::OrgId::one(), async move {
        let h = harness(pool).await;
        let payload = json!({ "work_order_id": h.work_order_id, "note": "b", "at": 1.5 });
        let applied = post_sync(
            h.service.clone(),
            &h.token,
            json!({ "sync_id": "sync-1", "operations": [{
                "request_id": "op-1",
                "operation": "WORK_ORDER_START",
                "created_at": created_at_value(datetime!(2026-06-12 09:00:00 UTC)),
                "payload": payload
            }] }),
        )
        .await;
        assert_eq!(applied.status, StatusCode::OK, "{:?}", applied.json);
        let (stored, hash): (Value, String) =
            sqlx::query_as("SELECT request_payload, payload_hash FROM offline_sync_requests")
                .fetch_one(&h.pool)
                .await
                .unwrap();
        assert_eq!(stored["payload"], payload);
        let envelope = json!({
            "user_id": stored["user_id"],
            "sync_id": "sync-1",
            "operation_type": "WORK_ORDER_START",
            "client_created_at": "2026-06-12T09:00:00Z",
            "payload": payload,
        });
        assert_eq!(stored, envelope);
        assert_eq!(hash, hex::encode(Sha256::digest(envelope.to_string())));
    })
    .await;
}
