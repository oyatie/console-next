// SPDX-License-Identifier: LicenseRef-Proprietary
//! An invite or a relink links an account only to an employee inside the editor's
//! own account-management scope.

use super::policy_role_ceiling::access_editor;
use super::*;

/// A workplace of its own legal entity, routed to a fresh branch.
async fn workplace(pool: &PgPool, founder: UserId) -> (uuid::Uuid, BranchId) {
    let branch = seed_branch(pool).await;
    let org = *OrgId::one().as_uuid();
    let entity = uuid::Uuid::new_v4();
    sqlx::query("INSERT INTO legal_entities (org_id,id,biz_kind,created_change_mode,created_by) VALUES ($1,$2,'INDIVIDUAL','SETUP',$3)")
        .bind(org).bind(entity).bind(founder.as_uuid()).execute(pool).await.unwrap();
    let id = sqlx::query_scalar("INSERT INTO workplaces (org_id,legal_entity_id,default_branch_id,created_change_mode,created_by) VALUES ($1,$2,$3,'SETUP',$4) RETURNING id")
        .bind(org).bind(entity).bind(branch.as_uuid()).bind(founder.as_uuid()).fetch_one(pool).await.unwrap();
    (id, branch)
}

/// An employee with no account, homed in `branch` when one is given.
async fn employee_homed_in(pool: &PgPool, branch: Option<BranchId>, number: &str) -> uuid::Uuid {
    let holder = seed_user(pool, "Former holder", &[], None).await;
    let employee = seed_employee_link(pool, holder, number, "Synthetic employee").await;
    sqlx::query("UPDATE users SET employee_id = NULL WHERE id = $1")
        .bind(holder.as_uuid())
        .execute(pool)
        .await
        .unwrap();
    let Some(branch) = branch else {
        return employee;
    };
    // The home branch is command-only; the fixture writes past its guard.
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE employees SET home_branch_id = $2 WHERE id = $1")
        .bind(employee)
        .bind(branch.as_uuid())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    employee
}

async fn invite(h: &Harness, token: &str, name: &str, employee: uuid::Uuid) -> (StatusCode, Value) {
    send(
        h,
        "POST",
        "/api/v1/users",
        token,
        Some(json!({ "display_name": name, "employee_id": employee })),
    )
    .await
}

async fn accounts_linked_to(pool: &PgPool, employee: uuid::Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM users WHERE employee_id = $1")
        .bind(employee)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_invite_links_only_an_employee_inside_the_inviters_scope(pool: PgPool) {
    let h = Harness::new(pool.clone()).await;
    let founder = seed_user(&pool, "Founder", &["SUPER_ADMIN"], None).await;
    let (here, here_branch) = workplace(&pool, founder).await;
    let (_, there_branch) = workplace(&pool, founder).await;
    let admin = access_editor(&pool, "Workplace admin", Some(here), founder).await;
    let token = h.token(admin, &[], vec![]).await;
    let inside = employee_homed_in(&pool, Some(here_branch), "SCOPE-IN").await;
    let outside = employee_homed_in(&pool, Some(there_branch), "SCOPE-OUT").await;

    let accounts = || async {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM users")
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    let unplaced = employee_homed_in(&pool, None, "SCOPE-NONE").await;
    let before = accounts().await;
    for employee in [outside, unplaced, uuid::Uuid::new_v4()] {
        let (status, body) = invite(&h, &token, "Outside invite", employee).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["error"]["code"], "forbidden");
        assert_eq!(
            accounts_linked_to(&pool, employee).await,
            0,
            "nothing linked"
        );
    }
    assert_eq!(accounts().await, before, "no account written");

    let (status, body) = invite(&h, &token, "Inside invite", inside).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["employee_id"], inside.to_string());

    // The founder and a tenant-wide account administrator still invite anyone, placed or not.
    let founder_token = h.token(founder, &["SUPER_ADMIN"], vec![]).await;
    let (status, body) = invite(&h, &founder_token, "Founder invite", outside).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let tenant_admin = access_editor(&pool, "Tenant admin", None, founder).await;
    let tenant_token = h.token(tenant_admin, &[], vec![]).await;
    let (status, body) = invite(&h, &tenant_token, "Tenant invite", unplaced).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_relink_names_only_an_employee_inside_the_editors_scope(pool: PgPool) {
    let h = Harness::new(pool.clone()).await;
    let founder = seed_user(&pool, "Founder", &["SUPER_ADMIN"], None).await;
    let (here, here_branch) = workplace(&pool, founder).await;
    let (_, there_branch) = workplace(&pool, founder).await;
    let admin = access_editor(&pool, "Workplace admin", Some(here), founder).await;
    let token = h.token(admin, &[], vec![]).await;
    let account = seed_user(&pool, "Workplace account", &[], Some(here_branch)).await;
    let relink = |employee: uuid::Uuid| {
        let (h, token) = (&h, &token);
        async move {
            let step_up = fresh_step_up_assertion(&h.pool, admin, "Workplace admin").await;
            send_patch(
                h,
                &format!("/api/v1/users/{account}"),
                token,
                json!({ "employee_id": employee, "step_up": step_up }),
            )
            .await
        }
    };

    let outside = employee_homed_in(&pool, Some(there_branch), "RELINK-OUT").await;
    let unplaced = employee_homed_in(&pool, None, "RELINK-NONE").await;
    for employee in [outside, unplaced] {
        let (status, body) = relink(employee).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["error"]["code"], "forbidden");
        assert_eq!(accounts_linked_to(&pool, employee).await, 0);
        let requests: i64 =
            sqlx::query_scalar("SELECT count(*) FROM account_link_requests WHERE user_id = $1")
                .bind(account.as_uuid())
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(requests, 0, "no link request opened");
    }

    let inside = employee_homed_in(&pool, Some(here_branch), "RELINK-IN").await;
    let (status, body) = relink(inside).await;
    assert!(status.is_success(), "{status} {body}");
}

/// Gives `account` one more role with these lines at a workplace of its own legal entity.
async fn grant_at(
    pool: &PgPool,
    account: UserId,
    site: uuid::Uuid,
    lines: &[(&str, &str)],
    by: UserId,
) {
    let org = *OrgId::one().as_uuid();
    let role = uuid::Uuid::new_v4();
    sqlx::query("INSERT INTO access_roles (org_id,id,name_ko,status,version,created_by) VALUES ($1,$2,$3,'ACTIVE',1,$4)")
        .bind(org).bind(role).bind(format!("role {role}")).bind(by.as_uuid()).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO access_role_versions (org_id,role_id,version,name_ko,status,change_mode,created_by) VALUES ($1,$2,1,$3,'ACTIVE','SETUP',$4)")
        .bind(org).bind(role).bind(format!("role {role}")).bind(by.as_uuid()).execute(pool).await.unwrap();
    for (domain, level) in lines {
        sqlx::query("INSERT INTO access_role_lines (org_id,role_id,version,domain,levels) VALUES ($1,$2,1,$3,ARRAY['view',$4])")
            .bind(org).bind(role).bind(domain).bind(level).execute(pool).await.unwrap();
    }
    sqlx::query("INSERT INTO access_grants (org_id,account_id,role_id,scope_kind,workplace_id,valid_from,effective_in_setup,change_mode,reason_code,granted_by) VALUES ($1,$2,$3,'WORKPLACE',$4,now() - interval '1 hour',true,'SETUP','INITIAL',$5)")
        .bind(org).bind(account.as_uuid()).bind(role).bind(site).bind(by.as_uuid()).execute(pool).await.unwrap();
}

/// An invite writes no branch membership, so the account is found by where its person works: a manager of one company
/// must not take somebody who has a login for one who has none.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_manager_of_one_company_sees_which_of_its_people_have_a_login(pool: PgPool) {
    let h = Harness::new(pool.clone()).await;
    let founder = seed_user(&pool, "Founder", &["SUPER_ADMIN"], None).await;
    let (here, here_branch) = workplace(&pool, founder).await;
    let (_, there_branch) = workplace(&pool, founder).await;
    let founder_token = h.token(founder, &["SUPER_ADMIN"], vec![]).await;
    let inside = employee_homed_in(&pool, Some(here_branch), "SEEN-IN").await;
    let outside = employee_homed_in(&pool, Some(there_branch), "SEEN-OUT").await;
    for employee in [inside, outside] {
        let (status, body) = invite(&h, &founder_token, "Invited", employee).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
    }
    // Moved here to there: the membership of before the move says nothing any more.
    let moved = seed_user(&pool, "Moved", &[], Some(here_branch)).await;
    let other = employee_homed_in(&pool, Some(there_branch), "SEEN-MOVED").await;
    sqlx::query("UPDATE users SET employee_id = $2 WHERE id = $1")
        .bind(moved.as_uuid())
        .bind(other)
        .execute(&pool)
        .await
        .unwrap();
    // An account of no employee still goes by its memberships.
    let helper = seed_user(&pool, "Helper", &[], Some(here_branch)).await;

    let manager = seed_user(&pool, "Manager of one company", &[], None).await;
    let lines = [("access", "edit"), ("hr_basic", "edit")];
    grant_at(&pool, manager, here, &lines, founder).await;
    let token = h.token(manager, &[], vec![]).await;
    for list in ["/api/v1/users", "/api/v1/directory/people"] {
        let (status, page) = send(&h, "GET", list, &token, None).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        let items = page["items"].as_array().unwrap();
        let has = |id: String| items.iter().any(|x| x["id"] == id);
        let person = |id: uuid::Uuid| items.iter().any(|x| x["employee_id"] == id.to_string());
        assert!(person(inside), "{list}: {page}");
        assert!(!person(outside), "{list}: {page}");
        assert!(!has(moved.to_string()), "{list}: {page}");
        assert!(has(helper.to_string()), "{list}: {page}");
        assert_eq!(page["total"], 2, "{list}: the count follows the same rule");
    }

    // Opening and blocking follow the list: nobody who is shown is "not found", nobody who left can be reached.
    let account = async |employee: uuid::Uuid| {
        sqlx::query_scalar::<_, uuid::Uuid>("SELECT id FROM users WHERE employee_id = $1")
            .bind(employee)
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    let (inside, outside) = (account(inside).await, account(outside).await);
    for (id, expected) in [
        (*moved.as_uuid(), StatusCode::NOT_FOUND),
        (outside, StatusCode::NOT_FOUND),
        (*helper.as_uuid(), StatusCode::OK),
        (inside, StatusCode::OK),
    ] {
        let one = format!("/api/v1/users/{id}");
        let (status, body) = send(&h, "GET", &one, &token, None).await;
        assert_eq!(status, expected, "{body}");
        let step_up = fresh_step_up_assertion(&pool, manager, "Manager of one company").await;
        let block = Some(json!({ "step_up": step_up }));
        let (status, body) = send(&h, "POST", &format!("{one}/deactivate"), &token, block).await;
        assert_eq!(status, expected, "{body}");
        let active: bool = sqlx::query_scalar("SELECT is_active FROM users WHERE id = $1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(active, expected == StatusCode::NOT_FOUND, "{id}");
    }
}

/// Two grants for two companies reach as far as one grant for both.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_manager_of_two_companies_by_two_grants_invites_in_both(pool: PgPool) {
    let h = Harness::new(pool.clone()).await;
    let founder = seed_user(&pool, "Founder", &["SUPER_ADMIN"], None).await;
    let (first, first_branch) = workplace(&pool, founder).await;
    let (second, second_branch) = workplace(&pool, founder).await;
    let (third, third_branch) = workplace(&pool, founder).await;
    let manager = access_editor(&pool, "Manager of two companies", Some(first), founder).await;
    grant_at(&pool, manager, second, &[("access", "edit")], founder).await;
    let token = h.token(manager, &[], vec![]).await;
    for (branch, number, expected) in [
        (first_branch, "TWO-1", StatusCode::CREATED),
        (second_branch, "TWO-2", StatusCode::CREATED),
        (third_branch, "TWO-3", StatusCode::FORBIDDEN),
    ] {
        let employee = employee_homed_in(&pool, Some(branch), number).await;
        let (status, body) = invite(&h, &token, "Invited", employee).await;
        assert_eq!(status, expected, "{number}: {body}");
    }

    // A grant that lets them see a third company without managing its accounts: what they see is more than they manage.
    grant_at(&pool, manager, third, &[("hr_basic", "edit")], founder).await;
    let employee = employee_homed_in(&pool, Some(first_branch), "TWO-4").await;
    let (status, body) = invite(&h, &token, "Invited", employee).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
}

/// One login opens everything of its person: a manager of one of their companies sees it and hears why it is not theirs
/// to give or to change, never where else the person works.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn somebody_who_also_works_elsewhere_is_seen_and_left_to_the_whole_company(pool: PgPool) {
    let h = Harness::new(pool.clone()).await;
    let founder = seed_user(&pool, "Founder", &["SUPER_ADMIN"], None).await;
    let (here, here_branch) = workplace(&pool, founder).await;
    let (_, there_branch) = workplace(&pool, founder).await;
    let founder_token = h.token(founder, &["SUPER_ADMIN"], vec![]).await;
    let only_here = employee_homed_in(&pool, Some(here_branch), "ONE-JOB").await;
    let both = employee_homed_in(&pool, Some(here_branch), "TWO-JOBS").await;
    let second_job = employee_homed_in(&pool, Some(there_branch), "TWO-JOBS-B").await;
    let person: uuid::Uuid =
        sqlx::query_scalar("INSERT INTO persons (org_id) VALUES ($1) RETURNING id")
            .bind(OrgId::one().as_uuid())
            .fetch_one(&pool)
            .await
            .unwrap();
    sqlx::query("DELETE FROM employee_person_bindings WHERE employee_id = ANY($1)")
        .bind(vec![both, second_job])
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO employee_person_bindings (org_id,employee_id,person_id,actor_id,payload_digest) SELECT $1,employee,$2,$3,$4 FROM unnest($5::uuid[]) employee")
        .bind(OrgId::one().as_uuid()).bind(person).bind(founder.as_uuid()).bind(vec![0_u8; 32]).bind(vec![both, second_job]).execute(&pool).await.unwrap();

    let manager = seed_user(&pool, "Manager of one company", &[], None).await;
    let lines = [("access", "edit"), ("hr_basic", "edit")];
    grant_at(&pool, manager, here, &lines, founder).await;
    let token = h.token(manager, &[], vec![]).await;
    let of = |employee: uuid::Uuid| format!("/api/v1/directory/people?employee_id={employee}");
    for (reader, employee, elsewhere) in [
        (&token, both, true),
        (&token, only_here, false),
        (&founder_token, both, false),
    ] {
        let (status, page) = send(&h, "GET", &of(employee), reader, None).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        assert_eq!(page["works_elsewhere"], elsewhere, "{page}");
    }
    let (_, page) = send(&h, "GET", "/api/v1/directory/people", &token, None).await;
    assert!(page.get("works_elsewhere").is_none(), "{page}");

    let (status, refused) = invite(&h, &token, "Invited", both).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(refused["error"]["code"], "works_elsewhere_too");
    let (status, invited) = invite(&h, &founder_token, "Invited", both).await;
    assert_eq!(status, StatusCode::CREATED, "{invited}");
    let one = format!("/api/v1/users/{}", invited["id"].as_str().unwrap());
    let (status, body) = send(&h, "GET", &one, &token, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let rename = json!({ "login": "other", "effective_date": "2026-01-02", "reason_code": "TYPO" });
    for (method, path, body) in [
        ("PATCH", one.clone(), json!({ "employee_id": null })),
        ("PATCH", one.clone(), json!({ "display_name": "Other" })),
        ("POST", format!("{one}/sign-in-id"), rename),
        ("POST", format!("{one}/deactivate"), json!({})),
    ] {
        let (status, refused) = send(&h, method, &path, &token, Some(body)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {path}: {refused}");
        assert_eq!(
            refused["error"]["code"], "works_elsewhere_too",
            "{method} {path}"
        );
    }
}
