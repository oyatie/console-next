// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who is asked about access on a closing department: whoever manages access where it is and
//! where it goes, holds all it gives, and does not hold it themselves.
use console_app::org_change_schedule::apply_due_org_changes;
use console_kernel_core::UserId;
use http::StatusCode;
use serde_json::json;
use sqlx::PgPool;
use time::Duration;
use uuid::Uuid;

use super::access_moves::{Manager, holds, scope, submit};
use super::fixture::{Tenant, day, tenant, today};
use super::harness::user;
use super::org_change_fixtures::grant_levels;

type Place<'a> = (&'a str, &'a str, Uuid);

async fn give(t: &Tenant, id: UserId, access: &[(&str, &[&str])], place: Place<'_>) {
    for (domain, levels) in access {
        grant_levels(&t.owner, id, domain, levels).await;
    }
    scope(t, *id.as_uuid(), place).await;
}

/// The access `manager` may decide on.
async fn offered(manager: &Manager, id: &str) -> Vec<Uuid> {
    let (status, body) = manager.moves(id).await;
    if status == StatusCode::NOT_FOUND {
        return Vec::new();
    }
    assert_eq!(status, StatusCode::OK, "{body}");
    let rows = body["moves"].as_array().unwrap().iter();
    let rows = rows.filter(|r| r["mayChoose"] == json!(true));
    let mut grants: Vec<Uuid> = rows
        .map(|r| r["grantId"].as_str().unwrap().parse().unwrap())
        .collect();
    grants.sort();
    grants
}

/// `who` is neither asked about `grant` nor able to decide on it unasked.
async fn refused(
    t: &Tenant,
    (who, manager): (&str, &mut Manager),
    id: &str,
    grant: Uuid,
    to: Uuid,
) {
    assert_eq!(offered(manager, id).await, [Uuid::nil(); 0], "{who}");
    assert_eq!(manager.waiting().await, [""; 0], "{who}");
    for to in [None, Some(("DEPARTMENT", to))] {
        let (status, body) = manager.choose(t, id, grant, to).await;
        let hidden = [StatusCode::NOT_FOUND, StatusCode::FORBIDDEN];
        assert!(hidden.contains(&status), "{who}: {status} {body}");
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn only_whoever_could_give_the_access_at_both_places_decides_on_it(pool: PgPool) {
    let t = tenant(pool).await;
    let access: (&str, &[&str]) = ("access", &["view", "edit"]);
    let full = [access, ("hr_basic", &["view", "edit"])];
    let company = ("LEGAL_ENTITY", "legal_entity_id", t.entity);
    let at = |i: usize| ("WORKPLACE", "workplace_id", t.workplaces[i]);
    let mut managers = Vec::new();
    for (access, place) in [
        (&full[..], company),
        (&full[..], at(0)),
        (&full[..], at(1)),
        (&full[..1], company),
    ] {
        let id = user(&t.owner, t.org, "MEMBER").await;
        give(&t, id, access, place).await;
        managers.push((id, Manager::new(&t, id, "MEMBER").await));
    }
    let [(both_id, both), (_, old), (_, new), (_, lesser)] = &mut managers[..] else {
        unreachable!()
    };
    let team = t.dept("Team", t.sites[0]).await;
    let other = t.dept("Other", t.sites[1]).await;
    let (_, grant) = holds(&t, team, ("hr_basic", &["view"])).await;
    let here = ("DEPARTMENT", "org_unit_id", team);
    give(&t, *both_id, &[("hr_basic", &["view"])], here).await;
    let own = "SELECT id FROM access_grants WHERE account_id = $1 AND org_unit_id = $2";
    let own = sqlx::query_scalar(own).bind(both_id.as_uuid()).bind(team);
    let own: Uuid = own.fetch_one(&t.owner).await.unwrap();
    let ops = json!([{"op": "DISSOLVE_ORG_UNIT", "orgUnitId": team, "mergedInto": other}]);
    let id = t.draft("DISSOLVE", team, ops, &day(3)).await;
    let (status, sent) = submit(&t, &id).await;
    assert_eq!(status, StatusCode::OK, "{sent}");

    assert_eq!(offered(both, &id).await, [grant]);
    refused(&t, ("the old place only", old), &id, grant, other).await;
    refused(&t, ("the new place only", new), &id, grant, other).await;
    refused(&t, ("less than the role gives", lesser), &id, grant, other).await;

    // Once the department is closed, only the place the access goes to is left to manage.
    let on = today() + Duration::days(3);
    assert_eq!(apply_due_org_changes(&t.owner, on).await, Ok(1));
    assert_eq!(offered(both, &id).await, [grant]);
    let mut all = vec![grant, own];
    all.sort();
    assert_eq!(offered(new, &id).await, all);
    refused(&t, ("the old place only", old), &id, grant, other).await;
    refused(&t, ("less than the role gives", lesser), &id, grant, other).await;
    let (status, body) = new.choose(&t, &id, grant, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}
