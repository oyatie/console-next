// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

pub(super) async fn enroll(pool: &PgPool, org: Uuid, on: bool) {
    sqlx::query("INSERT INTO tenant_module_enrollments(org_id,module_key,enabled,change_ref) VALUES($1,'notices',$2,$3)")
       .bind(org).bind(on).bind(Uuid::new_v4().to_string()).execute(pool).await.unwrap();
}
pub(super) async fn call(
    c: &Caller,
    method: &str,
    path: &str,
    body: Option<Value>,
    expected: StatusCode,
) -> Value {
    let (status, data) = c.call(method, path, body).await;
    assert_eq!(status, expected, "{method} {path} {data}");
    data
}
