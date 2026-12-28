// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

/// No code opens any more and nobody signed in: the list calls this state an expired code.
pub(super) async fn is_said(h: &Harness, pool: &PgPool, org: Uuid, token: &str) {
    sqlx::query(
        "UPDATE auth_bootstrap_credentials SET issued_at=now()-interval '2 days', expires_at=now()-interval '1 day' \
          WHERE org_id=$1",
    )
    .bind(org)
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(org_row(h, token, org).await["lifecycle"], "OPENED");
}
