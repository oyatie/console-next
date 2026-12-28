// SPDX-License-Identifier: LicenseRef-Proprietary
//! The departments beside the employee list stay within the reader's range: neither the name of
//! the department above nor anybody else's number is given away.
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::support::Ctx;
use crate::world::world;

async fn departments(ctx: &Ctx) -> Value {
    let uri = "/api/v1/employees/facets?with_departments=true";
    let (status, body) = ctx.call("GET", uri, None).await;
    assert!(status.is_success(), "{body}");
    json!({ "total": body["total"], "departments": body["departments"].as_array().unwrap().iter()
        .map(|d| json!([d["id"], d["parent_id"], d["count"]])).collect::<Vec<_>>() })
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_reader_is_not_told_of_the_department_above(pool: PgPool) {
    let mut w = world(pool).await;
    let (x, y, b) = (w.dept_x.clone(), w.dept_y.clone(), w.dept_b.clone());
    let mut tx = w.pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE org_unit_revisions SET attributes = attributes || jsonb_build_object('parent_id', $2::text) \
         WHERE org_unit_id = $1::uuid",
    )
    .bind(&x)
    .bind(&y)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let everything = departments(&w.ops).await;
    assert_eq!(everything["total"], 3);
    let all = everything["departments"].as_array().unwrap();
    assert_eq!(all.len(), 3);
    for expected in [json!([y, null, 2]), json!([x, y, 1]), json!([b, null, 1])] {
        assert!(all.contains(&expected), "{expected} in {everything}");
    }

    let reader = w.holder("DEPARTMENT", Some(&x)).await;
    assert_eq!(
        departments(&reader).await,
        json!({ "total": 1, "departments": [[x, null, 1]] })
    );
}
