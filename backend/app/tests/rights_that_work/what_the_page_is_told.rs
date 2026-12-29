// SPDX-License-Identifier: LicenseRef-Proprietary
//! The page offers what the server says of each record, so what it says is what the write then does.
use super::where_a_unit_lies::{Places, REFUSED, code_of, in_setup, places};
use super::*;

/// What the chart says of each record, by id: (changed directly, changed by a proposal).
fn told(nodes: &Value) -> BTreeMap<String, (bool, bool)> {
    let mut all = BTreeMap::new();
    for node in nodes.as_array().into_iter().flatten() {
        let says = |mark: &str| node[mark].as_bool().unwrap();
        let mark = (says("can_manage"), says("can_propose"));
        all.insert(node["id"].as_str().unwrap().to_owned(), mark);
        all.extend(told(&node["children"]));
    }
    all
}

async fn chart(who: &Ctx) -> BTreeMap<String, (bool, bool)> {
    let (status, chart) = who.call("GET", "/api/v1/org-structure", None).await;
    assert_eq!(status, StatusCode::OK, "{chart}");
    told(&chart["entities"])
}

async fn rename(p: &Places, who: &Ctx, unit: &str) -> StatusCode {
    let proposal = json!([{ "op": "RENAME_ORG_UNIT", "orgUnitId": unit, "name": "Renamed" }]);
    let body = json!({
        "kind": "REORG", "target": { "kind": "ORG_UNIT", "ref": unit, "label": "Unit" },
        "effectiveDate": support::today_kst(), "reason": "Review", "proposal": proposal });
    let (status, said) = who.call("POST", "/api/v1/org-changes", Some(body)).await;
    assert!(!status.is_server_error(), "{} {said}", p.w.org);
    status
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_right_over_one_department_proposes_there_and_below_and_is_told_so(pool: PgPool) {
    let p = in_setup(pool).await;
    let w = &p.w;
    let line = json!({ "kind": "DEPARTMENT", "name": "Line 1", "parent_org_unit_id": p.here[0] });
    let line = w.ok("POST", "/api/v1/org-structure/units", line).await;
    let line = line["id"].as_str().unwrap().to_owned();
    let mut holders = Vec::new();
    for read in [None, Some("org:view")] {
        holders.push(p.holder("DEPARTMENT", &p.here[0], read).await);
    }
    // Nothing is proposed before the company is at work.
    let before = chart(&holders[1]).await;
    assert!(
        before.values().all(|mark| *mark == (false, false)),
        "{before:?}"
    );
    go_live::go_live(&w.pool, w.org).await;
    for (who, all) in [(&holders[0], false), (&holders[1], true)] {
        let marks = chart(who).await;
        let proposed: Vec<_> = marks.iter().filter(|(_, mark)| mark.1).collect();
        let mut here = [&p.here[0], &line].map(|unit| (unit, &(false, true)));
        here.sort();
        assert_eq!(proposed, here, "the whole chart {all}");
        assert!(marks.values().all(|mark| !mark.0), "{marks:?}");
        assert_eq!(marks.contains_key(&p.here[1]), all);
        for unit in [&p.here[0], &line] {
            assert!(rename(&p, who, unit).await.is_success(), "{all} {unit}");
        }
        for unit in [&p.here[1], &p.beside[0], &p.elsewhere[0]] {
            let refused = [StatusCode::FORBIDDEN, StatusCode::NOT_FOUND];
            assert!(refused.contains(&rename(&p, who, unit).await), "{all}");
        }
        let direct = p.put_code(who, &p.here[0], "D-1").await;
        assert_eq!(direct.0, StatusCode::FORBIDDEN, "{direct:?}");
    }
    // Whoever changes a department directly may propose it as well.
    let at_workplace = p.holder("WORKPLACE", &w.wp_a, Some("org:view")).await;
    let marks = chart(&at_workplace).await;
    assert!(marks.values().all(|mark| mark.0 == mark.1), "{marks:?}");
    assert_eq!(marks[&line], (true, true));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_dissolved_department_says_who_may_open_it_again(pool: PgPool) {
    let p = places(pool).await;
    let w = &p.w;
    let idle = &p.here[1];
    // Somebody once held a right in it, so it is dissolved and not deleted.
    let once = add_user(&w.pool, w.org, &[]).await;
    let role = also_holds(w, once, &["org:view"], "WORKPLACE", &w.wp_a).await;
    give(w, once, role.unwrap(), "DEPARTMENT", idle, true).await;
    let act = |act: &str| format!("/api/v1/org-structure/units/{idle}/{act}");
    let pinned = async || Some(json!({ "expected_version": p.version(idle).await }));
    let gone = p.ops.call("POST", &act("dissolve"), pinned().await).await;
    assert!(gone.0.is_success(), "{gone:?}");

    let beside = p.holder("WORKPLACE", &p.sibling, Some("org:view")).await;
    let here = p.holder("WORKPLACE", &w.wp_a, None).await;
    for (who, may) in [(&beside, false), (&here, true), (&p.ops, true)] {
        let (status, end) = who.call("GET", &act("end-options"), None).await;
        assert_eq!(
            (status, &end["can_manage"]),
            (StatusCode::OK, &json!(may)),
            "{end}"
        );
        // It ends no more: what either end would answer.
        let ended = json!({ "allowed": false, "refusal": "org_unit_not_found" });
        assert_eq!((&end["delete"], &end["dissolve"]), (&ended, &ended));
    }
    let refused = beside
        .call("POST", &act("reactivate"), pinned().await)
        .await;
    assert_eq!(code_of(&refused), REFUSED, "{refused:?}");
    let back = here.call("POST", &act("reactivate"), pinned().await).await;
    assert!(back.0.is_success(), "{back:?}");
}
