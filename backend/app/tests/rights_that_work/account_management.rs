// SPDX-License-Identifier: LicenseRef-Proprietary
//! Account management held for less than the whole company: what it opens, and what the words beside the right say it
//! leaves out.
use super::{Served, add_user, also_holds, doors, holder, nodes, rows, world};
use crate::support::Ctx;
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_words_beside_account_management_say_what_its_place_leaves_out(pool: PgPool) {
    let w = world::world(pool).await;
    let r = rows::rows(&w).await;
    let served = Served::new(&w).await;
    let role = json!({ "name_ko": "Role", "lines": [{ "domain": "access", "levels": ["view"] }] });
    for (kind, node) in nodes(&w) {
        let web = served.holder(&w, &["access:edit"], kind, &node).await;
        let opens = async |method: &str, uri: &str, body: Option<Value>| {
            let (status, out) = web.call(method, uri, body).await;
            let refused = [StatusCode::FORBIDDEN, StatusCode::NOT_FOUND].contains(&status);
            assert!(
                status.is_success() || refused,
                "{kind} {uri}: {status} {out}"
            );
            status.is_success()
        };
        let give = Some(doors::give(&r, &w.dept_x));
        assert!(
            opens("POST", "/api/v1/access/grants/preview", give).await,
            "{kind}"
        );
        let logins = opens("GET", &doors::login(&r), None).await;
        let roles = opens("POST", "/api/v1/access/roles", Some(role.clone())).await;
        let reviews = opens("GET", "/api/v1/access/reviews", None).await;
        assert_eq!(roles, reviews, "{kind}");
        // One switch and one history for the whole company.
        let switch = Some(json!({ "enabled": true }));
        let flag = opens("PUT", "/api/v1/console/rollout/org-flag", switch).await;
        let history = opens("GET", "/api/v1/policy/audit-events", None).await;
        assert_eq!((flag, history), (roles, roles), "{kind}");

        let mine = web.call("GET", "/api/v1/access/me", None).await.1;
        let entries = mine["entries"].as_array().unwrap();
        let line = entries.iter().find(|e| e["level"] == "edit");
        let mut left_out = Vec::new();
        if !roles {
            left_out.push("tenant_wide_roles");
        }
        if !logins {
            left_out.push("accounts_from_workplace");
        }
        assert_eq!(line.unwrap()["caveats"], json!(left_out), "{kind}");
        assert_eq!(
            (roles, logins),
            (kind == "TENANT", kind != "DEPARTMENT"),
            "{kind}"
        );
    }
}

/// Turns the switch, reads the history of rights, and takes EXECUTIVE away from somebody.
async fn company_wide_acts(w: &world::World, web: &Ctx) -> [bool; 3] {
    let switch = Some(json!({ "enabled": true }));
    let flag = web
        .call("PUT", "/api/v1/console/rollout/org-flag", switch)
        .await;
    let history = web.call("GET", "/api/v1/policy/audit-events", None).await;
    let executive = add_user(&w.pool, w.org, &["EXECUTIVE"]).await;
    let uri = format!("/api/v1/policy/users/{executive}/assignment-preview");
    let mut taken = web
        .call("POST", &uri, Some(json!({ "system_roles": [] })))
        .await;
    if taken.0.is_success() {
        let body = json!({ "roles": [], "preview_acknowledged": true,
            "preview_receipt_id": taken.1["preview_receipt_id"] });
        taken = web
            .call("PATCH", &format!("/api/v1/users/{executive}"), Some(body))
            .await;
    }
    [flag, history, taken].map(|(status, said)| {
        let refused = [StatusCode::FORBIDDEN, StatusCode::NOT_FOUND].contains(&status);
        assert!(status.is_success() || refused, "{status} {said}");
        status.is_success()
    })
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn what_counts_for_the_company_asks_where_this_right_is_held_and_no_other(pool: PgPool) {
    let w = world::world(pool).await;
    let served = Served::new(&w).await;
    let company = w.org.to_string();
    let places = [("TENANT", &company), ("WORKPLACE", &w.wp_a)];
    for (own, reads) in [(places[0], places[1]), (places[1], places[0])] {
        for beside in [false, true] {
            let user = holder(&w, &["access:edit"], own.0, own.1).await;
            if beside {
                also_holds(&w, user, &["hr_basic:view"], reads.0, reads.1).await;
            }
            let web = served.signed_in(&w, user, &[]).await;
            let whole = own.0 == "TENANT";
            assert_eq!(
                company_wide_acts(&w, &web).await,
                [whole; 3],
                "{} beside {beside}",
                own.0
            );
        }
    }
}
