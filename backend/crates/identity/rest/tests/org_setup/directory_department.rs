// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use uuid::Uuid;

const DIRECTORY: &str = "/api/v1/directory/people";

/// A short employee number is part of many others, so a page of matches can miss the very person it is asked for:
/// asked for by the person, the account is always there.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn one_persons_account_is_found_by_the_person_not_by_a_page_of_matches(pool: PgPool) {
    let h = Harness::new(pool.clone()).await;
    let branch = seed_branch(&pool).await;
    let owner = seed_user(&pool, "Owner", &["SUPER_ADMIN"], None).await;
    for n in 0..21 {
        let other = seed_user(&pool, &format!("Alpha {n:02}"), &["MEMBER"], Some(branch)).await;
        seed_employee_link(&pool, other, &format!("17{n:02}"), "Other").await;
    }
    let asked = seed_user(&pool, "Zulu", &["MEMBER"], Some(branch)).await;
    let person = seed_employee_link(&pool, asked, "7", "Zulu").await;
    let token = h.token(owner, &["SUPER_ADMIN"], vec![]).await;
    let has = |page: &Value| {
        (page["items"].as_array().unwrap().iter()).any(|x| x["id"] == asked.to_string())
    };
    let (_, page) = send(
        &h,
        "GET",
        &format!("{DIRECTORY}?search=7&limit=20"),
        &token,
        None,
    )
    .await;
    // A drawn sign-in ID may hold a 7 too.
    assert!(page["total"].as_i64().unwrap() >= 22, "{page}");
    assert!(!has(&page), "the twenty matches before them fill the page");
    let (status, page) = send(
        &h,
        "GET",
        &format!("{DIRECTORY}?employee_id={person}&include_inactive=true"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["total"], 1);
    assert!(has(&page));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn directory_requires_the_live_unit_and_workplace_before_search_and_paging(pool: PgPool) {
    let h = Harness::new(pool.clone()).await;
    let org = *OrgId::one().as_uuid();
    let reader = seed_user(&pool, "Directory reader", &["MEMBER"], None).await;
    let owner = seed_user(&pool, "Role owner", &["SUPER_ADMIN"], None).await;
    let branch = seed_branch(&pool).await;
    let local = seed_user(&pool, "Zulu Local", &["MEMBER"], Some(branch)).await;
    let other = seed_user(&pool, "Alpha Other", &["MEMBER"], Some(branch)).await;
    let linked = seed_employee_link(&pool, local, "DIR001", "Zulu Local").await;
    let sibling = seed_employee_link(&pool, other, "DIR002", "Alpha Other").await;
    let entity = Uuid::new_v4();
    let (site, away) = (Uuid::new_v4(), Uuid::new_v4());
    let (unit, neighbor) = (Uuid::new_v4(), Uuid::new_v4());
    // rls-arming: ok the owner seeds two departments at the same workplace.
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("INSERT INTO legal_entities (org_id,id,needs_confirmation,created_change_mode) VALUES ($1,$2,true,'MIGRATION')")
        .bind(org).bind(entity).execute(tx.as_mut()).await.unwrap();
    for id in [site, away] {
        sqlx::query("INSERT INTO workplaces (org_id,id,legal_entity_id,needs_confirmation,created_change_mode) VALUES ($1,$2,$3,true,'MIGRATION')")
            .bind(org).bind(id).bind(entity).execute(tx.as_mut()).await.unwrap();
    }
    for (id, employee) in [(unit, linked), (neighbor, sibling)] {
        sqlx::query("INSERT INTO org_units (org_id,id) VALUES ($1,$2)")
            .bind(org)
            .bind(id)
            .execute(tx.as_mut())
            .await
            .unwrap();
        sqlx::query("INSERT INTO org_unit_revisions (org_id,org_unit_id,version,command_id,actor_id,payload_digest,attributes,receipt)
            VALUES ($1,$2,1,gen_random_uuid(),$3,$4,$5,'{}')")
            .bind(org).bind(id).bind(owner.as_uuid()).bind(vec![0u8; 32]).bind(json!({"status":"active"}))
            .execute(tx.as_mut()).await.unwrap();
        sqlx::query("INSERT INTO org_unit_placements (org_id,org_unit_id,legal_entity_id,workplace_id,valid_from,change_mode,command_id)
            VALUES ($1,$2,$3,$4,'2020-01-01','MIGRATION',gen_random_uuid())")
            .bind(org).bind(id).bind(entity).bind(site).execute(tx.as_mut()).await.unwrap();
        sqlx::query("UPDATE employees SET org_unit_id=$2 WHERE id=$1")
            .bind(employee)
            .bind(id)
            .execute(tx.as_mut())
            .await
            .unwrap();
        sqlx::query("INSERT INTO employment_assignments (org_id,employee_id,legal_entity_id,workplace_id,valid_from,cause,actor_id,command_id)
            VALUES ($1,$2,$3,$4,'2020-01-01','HIRE',$5,gen_random_uuid())")
            .bind(org).bind(employee).bind(entity).bind(site).bind(owner.as_uuid()).execute(tx.as_mut()).await.unwrap();
    }
    let role = Uuid::new_v4();
    sqlx::query("INSERT INTO access_roles (org_id,id,name_ko,status,version,created_by) VALUES ($1,$2,'Directory', 'ACTIVE',1,$3)")
        .bind(org).bind(role).bind(owner.as_uuid()).execute(tx.as_mut()).await.unwrap();
    sqlx::query("INSERT INTO access_role_versions (org_id,role_id,version,name_ko,status,change_mode,created_by) VALUES ($1,$2,1,'Directory','ACTIVE','SETUP',$3)")
        .bind(org).bind(role).bind(owner.as_uuid()).execute(tx.as_mut()).await.unwrap();
    sqlx::query("INSERT INTO access_role_lines (org_id,role_id,version,domain,levels) VALUES ($1,$2,1,'hr_basic',ARRAY['view'])")
        .bind(org).bind(role).execute(tx.as_mut()).await.unwrap();
    let grant: Uuid = sqlx::query_scalar("INSERT INTO access_grants (org_id,account_id,role_id,scope_kind,org_unit_id,valid_from,effective_in_setup,change_mode,reason_code,granted_by)
        VALUES ($1,$2,$3,'DEPARTMENT',$4,now()-interval '1 day',true,'SETUP','TEST',$5) RETURNING id")
        .bind(org).bind(reader.as_uuid()).bind(role).bind(unit).bind(owner.as_uuid()).fetch_one(tx.as_mut()).await.unwrap();
    tx.commit().await.unwrap();

    let token = h.token(reader, &["MEMBER"], vec![]).await;
    let (status, page) = send(&h, "GET", &format!("{DIRECTORY}?limit=1"), &token, None).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["total"], 1);
    assert_eq!(page["items"][0]["id"], local.to_string());
    assert_eq!(page["items"][0]["branch_ids"], json!([]));
    for filter in ["search=DIR002".to_owned(), format!("branch_id={branch}")] {
        let (status, page) = send(&h, "GET", &format!("{DIRECTORY}?{filter}"), &token, None).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        assert_eq!(page["total"], 0);
        assert_eq!(page["items"], json!([]));
    }

    // Who never held a role is for account management of the whole company, not for a reader of the list.
    let without_role = format!("{DIRECTORY}?without_role=true");
    let (status, _) = send(&h, "GET", &without_role, &token, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let manager = h.token(owner, &["SUPER_ADMIN"], vec![]).await;
    let (status, page) = send(&h, "GET", &without_role, &manager, None).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(
        page["total"], 2,
        "the two employees; the reader holds a role"
    );
    // rls-arming: ok the owner gives one of them a role that was taken away again.
    sqlx::query("INSERT INTO access_grants (org_id,account_id,role_id,scope_kind,valid_from,effective_in_setup,change_mode,reason_code,granted_by,status,revoked_by,revoked_at)
        VALUES ($1,$2,$3,'TENANT',now()-interval '1 day',true,'SETUP','TEST',$4,'REVOKED',$4,now())")
        .bind(org).bind(local.as_uuid()).bind(role).bind(owner.as_uuid()).execute(&pool).await.unwrap();
    let (_, page) = send(&h, "GET", &without_role, &manager, None).await;
    assert_eq!(page["total"], 1);
    assert_eq!(page["items"][0]["id"], other.to_string());

    // rls-arming: ok the owner moves the employee while the department link is stale.
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("UPDATE employment_assignments SET valid_to=entity_today() WHERE employee_id=$1 AND valid_to IS NULL AND superseded_at IS NULL")
        .bind(linked)
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query("INSERT INTO employment_assignments (org_id,employee_id,legal_entity_id,workplace_id,valid_from,cause,actor_id,command_id)
        VALUES ($1,$2,$3,$4,entity_today(),'TRANSFER',$5,gen_random_uuid())")
        .bind(org).bind(linked).bind(entity).bind(away).bind(owner.as_uuid()).execute(tx.as_mut()).await.unwrap();
    tx.commit().await.unwrap();
    let (status, page) = send(&h, "GET", DIRECTORY, &token, None).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["total"], 0);
    assert_eq!(page["items"], json!([]));
    // rls-arming: ok revoke behind the same bearer to prove the next request reauthorizes.
    sqlx::query(
        "UPDATE access_grants SET status='REVOKED',revoked_at=now(),revoked_by=$2 WHERE id=$1",
    )
    .bind(grant)
    .bind(owner.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        send(&h, "GET", DIRECTORY, &token, None).await.0,
        StatusCode::FORBIDDEN
    );
}
