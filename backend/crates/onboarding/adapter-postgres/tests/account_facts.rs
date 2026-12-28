// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The go-live preview tells accounts apart by what they lack, as the access pages do.
mod common;
use common::*;
use console_onboarding_adapter_postgres::OnboardingActor;
use console_onboarding_domain::Account;
use console_platform_test_support::seed_passkey;
use sqlx::PgPool;
use uuid::Uuid;

/// Gives `to` what `from` was given.
async fn same_grant(owner: &PgPool, from: &OnboardingActor, to: &OnboardingActor) {
    // rls-arming: ok owner-only synthetic setup; the preview reads through console_rt.
    sqlx::query("INSERT INTO access_grants (org_id,account_id,role_id,scope_kind,valid_from,effective_in_setup,change_mode,reason_code,granted_by) SELECT org_id,$2,role_id,scope_kind,valid_from,effective_in_setup,change_mode,reason_code,granted_by FROM access_grants WHERE account_id = $1")
        .bind(from.user.as_uuid())
        .bind(to.user.as_uuid())
        .execute(owner)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn accounts_are_named_by_what_they_lack(owner: PgPool) {
    let (store, a) = tenant(&owner).await;
    let org = *a.org.as_uuid();
    let mut people = Vec::new();
    for name in [
        "Granted", "Leader", "Ended", "Deleted", "Revoked", "Cook", "Nobody",
    ] {
        let who = hr(&owner, &a).await;
        // rls-arming: ok owner-only synthetic setup; the preview reads through console_rt.
        sqlx::query("UPDATE users SET display_name = $2 WHERE id = $1")
            .bind(who.user.as_uuid())
            .bind(name)
            .execute(&owner)
            .await
            .unwrap();
        people.push(who);
    }
    let [granted, leader, ended, deleted, revoked, cook, nobody] = &people[..] else {
        panic!("seven accounts")
    };
    for who in [leader, ended, deleted, revoked, cook] {
        seed_passkey(&owner, a.org, who.user).await;
    }
    grant_employees(&owner, &a, granted, true).await;
    for who in [leader, ended, deleted, revoked] {
        same_grant(&owner, granted, who).await;
    }
    let mut tx = owner.begin().await.unwrap();
    // A department's grant counts as well; which department it is does not matter here.
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query("UPDATE access_grants SET scope_kind = 'DEPARTMENT', org_unit_id = gen_random_uuid() WHERE account_id = $1")
        .bind(leader.user.as_uuid()).execute(tx.as_mut()).await.unwrap();
    sqlx::query(
        "UPDATE access_grants SET valid_to = now() - interval '1 hour' WHERE account_id = $1",
    )
    .bind(ended.user.as_uuid())
    .execute(tx.as_mut())
    .await
    .unwrap();
    let retired: Uuid = sqlx::query_scalar("INSERT INTO access_roles (org_id,id,name_ko,status,version,created_by) VALUES ($1,gen_random_uuid(),'Deleted role','RETIRED',1,$2) RETURNING id")
        .bind(org).bind(a.user.as_uuid()).fetch_one(tx.as_mut()).await.unwrap();
    sqlx::query("UPDATE access_grants SET role_id = $2 WHERE account_id = $1")
        .bind(deleted.user.as_uuid())
        .bind(retired)
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query("UPDATE access_grants SET status = 'REVOKED', revoked_at = now(), revoked_by = $2 WHERE account_id = $1")
        .bind(revoked.user.as_uuid()).bind(a.user.as_uuid()).execute(tx.as_mut()).await.unwrap();
    let employee: Uuid = sqlx::query_scalar("INSERT INTO employees (org_id,name,company,source_filename,source_sheet,source_row,source_key) VALUES ($1,'Cook','Test','fixture.xlsx','Roster',1,'cook') RETURNING id")
        .bind(org).fetch_one(tx.as_mut()).await.unwrap();
    sqlx::query("UPDATE users SET employee_id = $1 WHERE id = $2")
        .bind(employee)
        .bind(cook.user.as_uuid())
        .execute(tx.as_mut())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let preview = store.preview(&a).await.unwrap();
    let names = |list: &[Account]| list.iter().map(|x| x.name.clone()).collect::<Vec<_>>();
    let facts = &preview.details.account_facts;
    assert_eq!(names(&facts.before_sign_in), ["Granted", "Nobody"]);
    assert_eq!(names(&facts.grants_ended), ["Deleted", "Ended", "Revoked"]);
    assert_eq!(facts.employees_without_role, 1);
    assert_eq!(names(&facts.no_grant), ["Nobody"]);

    // A first sign-in in between leaves the confirmed preview standing; a right given does not.
    seed_passkey(&owner, a.org, nobody.user).await;
    let later = store.preview(&a).await.unwrap();
    assert_eq!(
        names(&later.details.account_facts.before_sign_in),
        ["Granted"]
    );
    assert_eq!(later.digest, preview.digest);
    same_grant(&owner, granted, nobody).await;
    assert_ne!(store.preview(&a).await.unwrap().digest, preview.digest);

    // Somebody hired again signs in with nothing yet: the login of the time before opens only their own papers.
    assert_eq!(preview.facts.people_not_signed_in, Some(0));
    sqlx::query("UPDATE users SET is_active = false, former_until = now() + interval '30 days' WHERE id = $1")
        .bind(cook.user.as_uuid()).execute(&owner).await.unwrap();
    let again = store.preview(&a).await.unwrap();
    assert_eq!(again.facts.people_not_signed_in, Some(1));
}
