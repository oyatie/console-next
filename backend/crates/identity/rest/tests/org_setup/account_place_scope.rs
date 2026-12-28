// SPDX-License-Identifier: LicenseRef-Proprietary
//! A login is seen and managed where its person works.
use super::*;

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

    // Seeing the staff of a third company gives no logins there, and takes none away where they manage them.
    grant_at(&pool, manager, third, &[("hr_basic", "edit")], founder).await;
    for (branch, number, expected) in [
        (first_branch, "TWO-4", StatusCode::CREATED),
        (third_branch, "TWO-5", StatusCode::FORBIDDEN),
    ] {
        let employee = employee_homed_in(&pool, Some(branch), number).await;
        let (status, body) = invite(&h, &token, "Invited", employee).await;
        assert_eq!(status, expected, "{number}: {body}");
    }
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
        ("PATCH", one.clone(), json!({ "phone": "010-0000-0001" })),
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
