// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

impl World {
    /// Somebody with two jobs here who holds a role since November and left the first job at the end of it.
    async fn works_on_elsewhere(&self, admin: UserId) -> UserId {
        let user = self.colleague("Two jobs").await;
        for sql in [
            "WITH job AS (INSERT INTO employees (org_id, company, name, position, hire_date, source_filename, source_sheet, \
                 source_row, source_key, employment_status, exit_date, exit_on) \
                 VALUES ($3, 'First Co', 'Two jobs', 'Cook', '2025-01-01', 'f', 's', 7, 'first job', 'EXITED', \
                 '2026-11-30', '2026-11-30') RETURNING id) \
             UPDATE users SET employee_id = (SELECT id FROM job) WHERE id = $1 AND $2 <> id",
            "WITH job AS (INSERT INTO employees (org_id, company, name, position, hire_date, source_filename, source_sheet, \
                 source_row, source_key, employment_status) \
                 VALUES ($3, 'Second Co', 'Two jobs', 'Cook', '2026-02-01', 'console', 'console', 1, 'second job', 'ACTIVE') RETURNING id) \
             INSERT INTO employee_person_bindings (org_id, employee_id, person_id, payload_digest, origin) \
             SELECT $3, job.id, own.person_id, own.payload_digest, 'binding' FROM job, employee_person_bindings own \
               JOIN users u ON u.org_id = own.org_id AND u.employee_id = own.employee_id WHERE u.id = $1 AND $2 <> u.id",
            "INSERT INTO access_grants (org_id, account_id, role_id, scope_kind, valid_from, granted_at, effective_in_setup, change_mode, reason_code, granted_by) \
             SELECT $3, $1, role_id, scope_kind, '2026-11-01', '2026-11-01', effective_in_setup, change_mode, reason_code, granted_by \
               FROM access_grants WHERE account_id = $2",
        ] {
            let done = sqlx::query(sql)
                .bind(user.as_uuid())
                .bind(admin.as_uuid())
                .bind(self.fx.org_a.as_uuid())
                .execute(&self.owner)
                .await
                .unwrap();
            assert_eq!(done.rows_affected(), 1, "{sql}");
        }
        user
    }

    async fn asked(&self, token: &str) -> Vec<Value> {
        let (status, page) = self.call("GET", INBOX, token, None).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        let items = page["items"].as_array().unwrap().iter();
        items
            .filter(|item| item["kind"] == "former_job_roles")
            .cloned()
            .collect()
    }
}

/// regression: somebody who left one job and kept another went on with every role, and nobody was asked.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_roles_from_before_a_job_ended_are_looked_at_once(owner: PgPool) {
    let w = last_owner(owner, "2099-12-31").await;
    let (admin, second) = (w.colleague("Admin").await, w.colleague("Second").await);
    w.administers_access(admin).await;
    let person = w.works_on_elsewhere(admin).await;
    let (ops, admin) = (
        w.token(w.fx.user_a, &["SUPER_ADMIN"]).await,
        w.token(admin, &[]).await,
    );
    let effective = format!("/api/v1/access/accounts/{}/effective", person.as_uuid());
    let keep = format!("/api/v1/access/accounts/{}/keep-roles", person.as_uuid());

    for token in [&ops, &admin] {
        let asked = w.asked(token).await;
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert_eq!(asked[0]["title"], "Two jobs");
        assert_eq!(asked[0]["site"], "First Co");
        assert_eq!(asked[0]["links"][0]["kind"], "account_access");
        assert_eq!(asked[0]["links"][0]["id"], json!(person));
        let (_, read) = w.call("GET", &effective, token, None).await;
        assert_eq!(
            read["former_job"],
            json!({ "company": "First Co", "last_day": "2026-11-30" })
        );
    }

    // Neither somebody who may not give roles nor the person, who administers access too, answers it.
    let own = w.token(person, &[]).await;
    assert!(w.asked(&own).await.is_empty(), "not one's own roles");
    let second = w.token(second, &[]).await;
    assert!(w.asked(&second).await.is_empty());
    for token in [&own, &second] {
        let (status, refused) = w.call("POST", &keep, token, Some(json!({}))).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    }
    assert_eq!(w.asked(&admin).await.len(), 1);

    for _ in 0..2 {
        let (status, kept) = w.call("POST", &keep, &admin, Some(json!({}))).await;
        assert_eq!(status, StatusCode::OK, "{kept}");
    }
    assert!(w.asked(&ops).await.is_empty());
    let (_, read) = w.call("GET", &effective, &admin, None).await;
    assert!(read.get("former_job").is_none(), "{read}");
    assert!(!read["entries"].as_array().unwrap().is_empty(), "they stay");
    let written: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE action = 'user.access.keep_after_exit' AND target_id = $1::text",
    )
    .bind(person.as_uuid())
    .fetch_one(&w.owner)
    .await
    .unwrap();
    assert_eq!(written, 1);
}

/// Taking the last role away answers it too, and a role given after the last day never asks.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn only_roles_from_before_the_last_day_ask(owner: PgPool) {
    let w = last_owner(owner, "2099-12-31").await;
    let admin = w.colleague("Admin").await;
    w.administers_access(admin).await;
    let person = w.works_on_elsewhere(admin).await;
    let token = w.token(admin, &[]).await;
    assert_eq!(w.asked(&token).await.len(), 1);

    for sql in [
        "UPDATE access_grants SET status = 'REVOKED', revoked_at = now(), revoked_by = granted_by WHERE account_id = $1",
        "INSERT INTO access_grants (org_id, account_id, role_id, scope_kind, valid_from, effective_in_setup, change_mode, reason_code, granted_by) \
         SELECT org_id, account_id, role_id, scope_kind, now(), effective_in_setup, change_mode, reason_code, granted_by FROM access_grants WHERE account_id = $1",
    ] {
        sqlx::query(sql)
            .bind(person.as_uuid())
            .execute(&w.owner)
            .await
            .unwrap();
        assert!(w.asked(&token).await.is_empty(), "{sql}");
    }
}
