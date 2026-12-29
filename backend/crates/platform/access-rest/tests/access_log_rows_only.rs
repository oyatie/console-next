// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod support;

use axum::http::{Method, StatusCode};
use console_kernel_core::OrgId;
use console_platform_access::log_review::{FLAG_CODES, list::prepare_in_tx};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::BTreeSet;
use support::world;

const PATH: &str = "/api/v1/access/access-log?period=2026-09";

/// 900 events scattered over people, nobody, days, hours, actions and outcomes; many share their time.
async fn scatter(w: &support::World) {
    for (key, value) in [
        ("bulk_subjects_min", 150),
        ("denied_min", 2),
        ("off_hours_min", 80),
    ] {
        sqlx::query("INSERT INTO tenant_setting_overrides(org_id,key,value,set_by,reason_code,effective_from) VALUES($1,$2,$3,$4,'POLICY_REVIEW',clock_timestamp())")
            .bind(w.org).bind(format!("access_log_review.flag.{key}")).bind(json!(value)).bind(w.ops.as_uuid()).execute(&w.owner).await.unwrap();
    }
    sqlx::query("INSERT INTO audit_events(org_id,actor,action,target_type,target_id,trace_id,span_id,occurred_at,created_at,after_snap,outcome) \
        SELECT $1,($2::uuid[])[a%6+1],(ARRAY['employee.read','employee.export','employee.rrn_reveal','access_log.review_read','employee.read'])[b%5+1], \
          CASE WHEN c%4=0 THEN 'user' ELSE 'employee' END,'test',repeat('a',32),repeat('b',16), \
          '2026-08-31T15:00:00Z'::timestamptz+(a%2592000)*interval '1 second','2026-08-31T15:00:00Z'::timestamptz+(b%240)*interval '3 hours', \
          jsonb_strip_nulls(jsonb_build_object('self_read',c%9=0,'subject_count',c%60,'export_purpose',CASE WHEN c%5=0 THEN 'payroll' END)), \
          CASE WHEN b%7=0 THEN 'DENIED' ELSE 'ALLOWED' END \
        FROM (SELECT ('x'||substr(md5(n::text),1,7))::bit(28)::int AS a,('x'||substr(md5(n::text),9,7))::bit(28)::int AS b, \
          ('x'||substr(md5(n::text),17,7))::bit(28)::int AS c FROM generate_series(1,900) n) r")
        .bind(w.org)
        .bind([Some(w.hr), Some(w.hr2), Some(w.ops), Some(w.hr), None, Some(w.hr2)].map(|u| u.map(|u| *u.as_uuid())))
        .execute(&w.owner).await.unwrap();
}

async fn get(w: &support::World, suffix: &str) -> Value {
    let (status, body) = w
        .call(Method::GET, &format!("{PATH}{suffix}"), w.ops, None)
        .await;
    assert_eq!(status, StatusCode::OK, "{suffix}: {body}");
    body
}

/// Every row of one view, and its first page. `further` is what the caller adds to each further page.
async fn rows(w: &support::World, view: &str, further: &str) -> (Vec<Value>, Value) {
    let view = &format!("{view}&limit=150");
    let first = get(w, view).await;
    let mut rows = first["items"].as_array().unwrap().clone();
    let mut cursor = first["next_cursor"].clone();
    while let Some(next) = cursor.as_str() {
        let page = get(w, &format!("{view}{further}&cursor={next}")).await;
        let counted = further.is_empty();
        assert_eq!(page.get("totals").is_some(), counted, "{view}");
        assert_eq!(page.get("filter_options").is_some(), counted, "{view}");
        rows.extend(page["items"].as_array().unwrap().iter().cloned());
        cursor = page["next_cursor"].clone();
    }
    (rows, first)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn rows_alone_carry_the_flags_and_order_of_the_counted_month(pool: PgPool) {
    let w = world(pool).await;
    scatter(&w).await;
    let actor = format!("&actor={}", w.hr2);
    for narrowed in [
        "",
        &actor,
        "&action=employee.export&target_type=employee",
        "&from=2026-09-05&to=2026-09-20",
        "&search=repeat",
        "&search=payroll&from=2026-09-05",
    ] {
        let (all, first) = rows(&w, narrowed, "").await;
        assert!(all.len() > 20, "{narrowed}: {}", all.len());
        assert_eq!(
            rows(&w, narrowed, "&rows_only=true").await.0,
            all,
            "{narrowed}"
        );
        let marked: Vec<_> = all
            .iter()
            .filter(|row| row["flags"] != json!([]))
            .cloned()
            .collect();
        let view = format!("{narrowed}&flagged=true");
        assert_eq!(rows(&w, &view, "").await.0, marked, "{view}");
        assert_eq!(rows(&w, &view, "&rows_only=true").await.0, marked, "{view}");
        let count = |code: &str| {
            let has = |row: &&Value| row["flags"].as_array().unwrap().contains(&json!(code));
            marked.iter().filter(has).count()
        };
        let by_flag: serde_json::Map<_, _> = FLAG_CODES
            .iter()
            .map(|code| (code.to_string(), json!(count(code))))
            .collect();
        assert_eq!(
            first["totals"],
            json!({"events":all.len(),"flagged":marked.len(),"by_flag":by_flag}),
            "{narrowed}"
        );
        if narrowed.is_empty() {
            assert_eq!(all.len(), 900);
            for code in FLAG_CODES {
                assert!(
                    (1..800).contains(&count(code)),
                    "{code} must split the rows"
                );
            }
            // What a review of the same month freezes.
            let mut tx = w.rt.begin().await.unwrap();
            sqlx::query("SELECT set_config('app.current_org',$1,true)")
                .bind(w.org.to_string())
                .execute(tx.as_mut())
                .await
                .unwrap();
            let frozen = prepare_in_tx(tx.as_mut(), OrgId::from_uuid(w.org), "2026-09")
                .await
                .unwrap();
            assert_eq!(frozen.totals(), &first["totals"]);
            let frozen = serde_json::to_value(frozen).unwrap();
            let of = |rows: &Value| -> Vec<_> {
                let rows = rows.as_array().unwrap().iter();
                rows.map(|row| (row["event_id"].clone(), row["flags"].clone()))
                    .collect()
            };
            assert_eq!(of(&frozen["flagged"]), of(&json!(marked)));
        }
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn rows_alone_record_only_the_people_shown_and_refuse_unreadable_filters(pool: PgPool) {
    let w = world(pool).await;
    scatter(&w).await;
    let page = get(&w, "&rows_only=true&limit=3").await;
    let shown: BTreeSet<_> = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row["actor_id"].as_str())
        .collect();
    let recorded: Value = sqlx::query_scalar("SELECT after_snap->'subject_ids' FROM audit_events WHERE org_id=$1 AND action='access_log.review_read' AND created_at>'2026-10-01'")
        .bind(w.org).fetch_one(&w.owner).await.unwrap();
    assert_eq!(recorded, json!(shown));
    let nobody = get(
        &w,
        "&rows_only=true&actor=00000000-0000-4000-8000-000000000000",
    )
    .await;
    assert_eq!(nobody["items"], json!([]));
    for filter in ["actor=someone", "action=%00", "from=2026-08-31"] {
        let path = format!("{PATH}&rows_only=true&{filter}");
        let (status, body) = w.call(Method::GET, &path, w.ops, None).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{filter}: {body}");
        assert_eq!(body["error"]["code"], "filter_invalid", "{filter}");
    }
}
