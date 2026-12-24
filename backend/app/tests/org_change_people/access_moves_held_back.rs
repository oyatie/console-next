// SPDX-License-Identifier: LicenseRef-Proprietary
//! A chosen move is carried out only if the day still finds what was chosen; the department
//! closes either way, and what could not be moved is asked of whoever manages access. A
//! closing that would leave nobody to ask is refused.
use console_app::org_change_schedule::apply_due_org_changes;
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use time::Duration;
use uuid::Uuid;

use super::access_moves::{Manager, closing, held, holds, places, state, submit};
use super::fixture::{CHANGES, Tenant, day, seed, tenant, today};
use super::harness::user;
use super::late::refusals;
use super::org_change_fixtures::grant_levels;

/// Schedules the closing of a department whose one access moves to the second workplace, has
/// `meanwhile` happen before its day, and answers what the day made of it.
async fn after(
    pool: PgPool,
    meanwhile: impl AsyncFn(&Tenant, Uuid, Uuid),
) -> (Vec<Uuid>, Value, usize) {
    let t = tenant(pool).await;
    let mut drafter = Manager::drafter(&t).await;
    let other = Manager::on(&t, ("WORKPLACE", "workplace_id", t.workplaces[0])).await;
    let (team, account, grant) = held(&t, t.sites[0]).await;
    let id = closing(&t, team, &day(3)).await;
    let there = Some(("WORKPLACE", t.workplaces[1]));
    let (status, kept) = drafter.choose(&t, &id, grant, there).await;
    assert_eq!((status, state(&kept)), (StatusCode::OK, "MOVES"), "{kept}");
    let (status, sent) = submit(&t, &id).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    meanwhile(&t, account, grant).await;
    let on = today() + Duration::days(3);
    assert_eq!(
        apply_due_org_changes(&t.owner, on).await,
        Ok(1),
        "the closing goes through"
    );
    assert_eq!(t.request(&id).await["status"], "APPLIED");
    let (_, moves) = other.moves(&id).await;
    let waiting = other.waiting().await.len();
    (
        places(&t, account).await,
        moves["moves"][0].clone(),
        waiting,
    )
}

async fn sql(t: &Tenant, sql: &str) {
    seed(&t.owner, t.org, sql.to_owned()).await;
}

fn task(got: &(Vec<Uuid>, Value, usize), code: &str) {
    let (places, row, waiting) = got;
    assert_eq!(places, &[Uuid::nil(); 0], "{row}");
    assert_eq!(
        (&row["state"], &row["code"]),
        (&json!("NOT_MOVED"), &json!(code)),
        "{row}"
    );
    assert_eq!(*waiting, 1);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn who_chose_may_not_manage_access_any_more(pool: PgPool) {
    let got = after(pool, async |t, _, _| {
        sql(t, &format!("UPDATE users SET is_tenant_ops = false, principal_kind = 'TENANT_PERSON' WHERE id = '{}'", t.actor)).await;
    });
    task(&got.await, "access_denied");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_access_has_another_end(pool: PgPool) {
    let got = after(pool, async |t, _, grant| {
        sql(t, &format!("UPDATE access_grants SET valid_to = now() + interval '30 days' WHERE id = '{grant}'")).await;
    });
    task(&got.await, "access_changed");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_role_gives_more_than_it_did(pool: PgPool) {
    let got = after(pool, async |t, _, grant| {
        let role = format!("(SELECT role_id FROM access_grants WHERE id = '{grant}')");
        sql(t, &format!(
            "INSERT INTO access_role_versions (org_id, role_id, version, name_ko, status, change_mode, created_by) \
             SELECT org_id, id, 2, name_ko, 'ACTIVE', 'OPERATING', created_by FROM access_roles WHERE id = {role}; \
             INSERT INTO access_role_lines (org_id, role_id, version, domain, levels) \
             SELECT org_id, id, 2, 'hr_basic', '{{view,edit}}' FROM access_roles WHERE id = {role}; \
             UPDATE access_roles SET version = 2 WHERE id = {role};"
        )).await;
    });
    task(&got.await, "access_changed");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_place_is_not_open_yet(pool: PgPool) {
    let got = after(pool, async |t, _, _| {
        let (org, place, opens) = (t.org, t.workplaces[1], day(9));
        sql(t, &format!(
            "INSERT INTO workplace_revisions (org_id, workplace_id, version, command_id, effective_from, name, \
             opened_on, status, change_mode, reason_code, payload_digest, settings_snapshot) VALUES ('{org}', \
             '{place}', 1, gen_random_uuid(), '{opens}', 'Second', '{opens}', 'CONTINUING', 'MIGRATION', 'TEST', \
             decode(repeat('00', 32), 'hex'), '{{}}')"
        )).await;
    });
    task(&got.await, "scope_node_not_open");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_place_is_closed(pool: PgPool) {
    let got = after(pool, async |t, _, _| {
        let (place, on) = (t.workplaces[1], day(1));
        sql(
            t,
            &format!("UPDATE workplaces SET closed_on = '{on}' WHERE id = '{place}'"),
        )
        .await;
    });
    task(&got.await, "scope_node_closed");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn somebody_who_left_needs_nothing(pool: PgPool) {
    let (places, row, waiting) = after(pool, async |t, account, _| {
        sql(
            t,
            &format!("UPDATE users SET is_active = false WHERE id = '{account}'"),
        )
        .await;
    })
    .await;
    assert_eq!((places, waiting), (vec![], 0), "{row}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn access_revoked_by_hand_stays_revoked(pool: PgPool) {
    let (places, row, waiting) = after(pool, async |t, _, grant| {
        sql(t, &format!(
            "UPDATE access_grants SET status = 'REVOKED', revoked_at = now(), revoked_by = '{}' WHERE id = '{grant}'",
            t.actor
        )).await;
    })
    .await;
    assert_eq!((places, waiting), (vec![], 0), "{row}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_chosen_for_the_access_has_gone_elsewhere(pool: PgPool) {
    let t = tenant(pool).await;
    let mut drafter = Manager::drafter(&t).await;
    let (team, account, grant) = held(&t, t.sites[0]).await;
    let other = t.dept("Other", t.sites[0]).await;
    let id = closing(&t, team, &day(3)).await;
    drafter
        .choose(&t, &id, grant, Some(("DEPARTMENT", other)))
        .await;
    submit(&t, &id).await;
    let ops = json!([{"op": "MOVE_ORG_UNIT", "orgUnitId": other, "parentId": t.sites[1]}]);
    let (status, moved) = t.change("REORG", other, ops, &day(0)).await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    let on = today() + Duration::days(3);
    assert_eq!(apply_due_org_changes(&t.owner, on).await, Ok(1));
    assert_eq!(places(&t, account).await, [Uuid::nil(); 0]);
    let (_, moves) = drafter.moves(&id).await;
    assert_eq!(
        (state(&moves), &moves["moves"][0]["code"]),
        ("NOT_MOVED", &json!("place_moved"))
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn somebody_who_manages_one_workplace_decides_what_is_theirs(pool: PgPool) {
    let t = tenant(pool).await;
    let mut here = Manager::on(&t, ("WORKPLACE", "workplace_id", t.workplaces[0])).await;
    let elsewhere = Manager::on(&t, ("WORKPLACE", "workplace_id", t.workplaces[1])).await;
    let (team, account, grant) = held(&t, t.sites[0]).await;
    let id = closing(&t, team, &day(3)).await;
    // Nobody else reads a draft.
    assert_eq!(here.moves(&id).await.0, StatusCode::NOT_FOUND);
    let (status, sent) = submit(&t, &id).await;
    assert_eq!(status, StatusCode::OK, "{sent}");

    assert_eq!(here.waiting().await, [id.clone()]);
    assert_eq!(elsewhere.waiting().await, [""; 0]);
    assert_eq!(elsewhere.moves(&id).await.0, StatusCode::NOT_FOUND);
    let (status, open) = here.moves(&id).await;
    assert_eq!(status, StatusCode::OK, "{open}");
    let row = &open["moves"][0];
    assert_eq!(
        (&row["state"], &row["mayChoose"]),
        (&json!("UNDECIDED"), &json!(true))
    );
    assert_eq!(row["suggested"]["nodeId"], json!(t.workplaces[0]), "{row}");

    // Not to a place they do not manage.
    let (status, refused) = here
        .choose(&t, &id, grant, Some(("WORKPLACE", t.workplaces[1])))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    let (status, chosen) = here
        .choose(&t, &id, grant, Some(("WORKPLACE", t.workplaces[0])))
        .await;
    assert_eq!(status, StatusCode::OK, "{chosen}");
    assert_eq!(here.waiting().await, [""; 0]);
    let on = today() + Duration::days(3);
    assert_eq!(apply_due_org_changes(&t.owner, on).await, Ok(1));
    assert_eq!(places(&t, account).await, [t.workplaces[0]]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn strong_access_is_told_of_at_the_choice_and_waits_from_there(pool: PgPool) {
    let t = tenant(pool).await;
    let mut drafter = Manager::drafter(&t).await;
    let team = t.dept("Team", t.sites[0]).await;
    let (account, grant) = holds(&t, team, ("access", &["view", "edit"])).await;
    let id = closing(&t, team, &day(9)).await;
    let told = async || t.audits("access.grant.pending").await;
    let there = Some(("WORKPLACE", t.workplaces[0]));
    let (status, kept) = drafter.choose(&t, &id, grant, there).await;
    assert_eq!(status, StatusCode::OK, "{kept}");
    assert_eq!(told().await, 1, "told at the choice");
    drafter.choose(&t, &id, grant, there).await;
    assert_eq!(told().await, 1, "the same choice is not told again");
    let first: time::OffsetDateTime = waits(&t).await;
    drafter
        .choose(&t, &id, grant, Some(("WORKPLACE", t.workplaces[1])))
        .await;
    assert_eq!(told().await, 2, "another place starts the wait again");
    assert!(waits(&t).await > first);
    assert_eq!(places(&t, account).await, [team]);
}

async fn waits(t: &Tenant) -> time::OffsetDateTime {
    sqlx::query_scalar("SELECT activates_at FROM org_change_access_moves")
        .fetch_one(&t.owner)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_closing_never_ends_the_last_access_that_manages_access(pool: PgPool) {
    let t = tenant(pool).await;
    let team = t.dept("Team", t.sites[0]).await;
    holds(&t, team, ("access", &["view", "edit"])).await;
    let id = closing(&t, team, &day(3)).await;
    let path = format!("{CHANGES}/{id}/preflight");
    let (_, checked) = t.ops.send("POST", &path, Some(json!({})), false).await;
    let blocked = &checked["preflight"]["blockers"][0]["code"];
    assert_eq!(blocked, "last_access_manager", "{checked}");
    let (status, refused) = submit(&t, &id).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");

    // Another manager lets it be sent; without them the day refuses it.
    let second = user(&t.owner, t.org, "MEMBER").await;
    grant_levels(&t.owner, second, "access", &["view", "edit"]).await;
    let (status, sent) = submit(&t, &id).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    sql(
        &t,
        &format!(
            "UPDATE users SET is_active = false WHERE id = '{}'",
            second.as_uuid()
        ),
    )
    .await;
    let on = today() + Duration::days(3);
    assert_eq!(apply_due_org_changes(&t.owner, on).await, Ok(0));
    let change = t.request(&id).await;
    assert_eq!(change["status"], "APPROVED");
    assert_eq!(refusals(&change), ["LAST_ACCESS_MANAGER"]);
}
