// SPDX-License-Identifier: LicenseRef-Proprietary
//! The right to change departments counts where it was given: for every department at that place or under it, by
//! where the department lies when it is written, and for no other. What else the holder may read moves nothing.
use super::*;

pub(super) const REFUSED: (StatusCode, &str) = (StatusCode::FORBIDDEN, "out_of_scope");

/// The company with a second workplace in legal entity A, and two departments at each of the three workplaces.
pub(super) struct Places {
    pub w: World,
    pub served: Served,
    pub ops: Ctx,
    /// The second workplace of A, with one person on its own unit, and the workplace of B.
    pub sibling: String,
    pub sibling_person: String,
    pub site_b: String,
    /// Departments at workplace A, at its sibling, and in legal entity B: (somebody works there, nobody does).
    pub here: [String; 2],
    pub beside: [String; 2],
    pub elsewhere: [String; 2],
}

async fn unit(w: &World, name: &str, at: (&str, &str)) -> String {
    let body = json!({ "kind": "DEPARTMENT", "name": name, at.0: at.1 });
    let made = w.ok("POST", "/api/v1/org-structure/units", body).await;
    made["id"].as_str().unwrap().to_owned()
}

/// The company while it is still being set up: departments are added and moved directly.
pub(super) async fn in_setup(pool: PgPool) -> Places {
    let w = world::world_in_setup(pool, json!([{ "domain": "org", "levels": ["edit"] }])).await;
    let (sibling, _, sibling_person) = w.sibling().await;
    let site_b: String =
        sqlx::query_scalar("SELECT id::text FROM workplaces WHERE legal_entity_id = $1::uuid")
            .bind(&w.le_b)
            .fetch_one(&w.pool)
            .await
            .unwrap();
    let new = async |name: &str, site: &str| unit(&w, name, ("workplace_id", site)).await;
    let here = [w.dept_x.clone(), new("Night shift", &w.wp_a).await];
    let beside = [
        new("Assembly", &sibling).await,
        new("Day shift", &sibling).await,
    ];
    let elsewhere = [w.dept_b.clone(), new("Night shift", &site_b).await];
    let served = Served::new(&w).await;
    Places {
        ops: served.signed_in(&w, w.ops.user, world::ADMIN).await,
        w,
        served,
        sibling,
        sibling_person,
        site_b,
        here,
        beside,
        elsewhere,
    }
}

/// The company at work.
pub(super) async fn places(pool: PgPool) -> Places {
    let p = in_setup(pool).await;
    go_live::go_live(&p.w.pool, p.w.org).await;
    p
}

impl Places {
    /// Somebody who may change departments at (`kind`, `node`) and also `read` the whole company.
    pub async fn holder(&self, kind: &str, node: &str, read: Option<&str>) -> Ctx {
        let user = holder(&self.w, &["org:edit"], kind, node).await;
        if let Some(read) = read {
            also_holds(&self.w, user, &[read], "TENANT", &self.w.org.to_string()).await;
        }
        self.served.signed_in(&self.w, user, &[]).await
    }

    pub async fn version(&self, unit: &str) -> i64 {
        sqlx::query_scalar(
            "SELECT max(version)::bigint FROM org_unit_revisions WHERE org_unit_id = $1::uuid",
        )
        .bind(unit)
        .fetch_one(&self.w.pool)
        .await
        .unwrap()
    }

    pub async fn put_code(&self, who: &Ctx, unit: &str, code: &str) -> (StatusCode, Value) {
        let body = json!({ "expected_version": self.version(unit).await, "code": code });
        let uri = format!("/api/v1/org-structure/units/{unit}/details");
        who.call("PUT", &uri, Some(body)).await
    }

    /// Every direct write on `[used, idle]`, one after the other, each on what the one before left. `empty` is
    /// erased.
    /// The second one is dissolved and opened again, which takes a department that was in use once.
    async fn every_write(
        &self,
        who: &Ctx,
        [used, idle]: &[String; 2],
        empty: &str,
        person: &str,
    ) -> Vec<(String, StatusCode, Value)> {
        let mut said = Vec::new();
        let mut keep = |what: &str, (status, body): (StatusCode, Value)| {
            said.push((what.to_owned(), status, body));
        };
        let code = Uuid::new_v4().simple().to_string()[..8].to_owned();
        keep("code", self.put_code(who, used, &code).await);
        let heads = format!("/api/v1/org-units/{idle}/heads");
        let head = json!({ "employee_id": person, "head_role": "PRIMARY" });
        let mut appointed = who.call("POST", &heads, Some(head.clone())).await;
        keep("head", appointed.clone());
        if !appointed.0.is_success() {
            appointed = self.ops.call("POST", &heads, Some(head)).await;
        }
        let end = format!(
            "/api/v1/org-heads/{}/end",
            appointed.1["id"].as_str().unwrap()
        );
        let ended = who.call("POST", &end, Some(json!({}))).await;
        if !ended.0.is_success() {
            self.ops.call("POST", &end, Some(json!({}))).await;
        }
        keep("end of head", ended);
        for act in ["dissolve", "reactivate"] {
            let uri = format!("/api/v1/org-structure/units/{idle}/{act}");
            let body = json!({ "expected_version": self.version(idle).await });
            keep(act, who.call("POST", &uri, Some(body)).await);
        }
        let uri = format!("/api/v1/org-structure/units/{empty}/erase");
        keep(
            "erase",
            who.call("POST", &uri, Some(json!({ "expected_version": 1 })))
                .await,
        );
        said
    }
}

/// Which records of a chart its reader may change, by id.
pub(super) fn marks(nodes: &Value) -> BTreeMap<String, bool> {
    (nodes.as_array().into_iter().flatten())
        .flat_map(|node| {
            let mut below = marks(&node["children"]);
            below.insert(
                node["id"].as_str().unwrap().to_owned(),
                node["can_manage"].as_bool().unwrap(),
            );
            below
        })
        .collect()
}

pub(super) fn code_of(answer: &(StatusCode, Value)) -> (StatusCode, &str) {
    (answer.0, answer.1["error"]["code"].as_str().unwrap_or(""))
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn departments_are_changed_at_the_place_of_the_right_and_nowhere_else(pool: PgPool) {
    let p = in_setup(pool).await;
    let w = &p.w;
    // One department to erase for each holder below: a new one is an org change once the company is at work.
    let mut empties = [const { Vec::new() }; 3];
    for (made, units) in empties.iter_mut().zip([&p.here, &p.beside, &p.elsewhere]) {
        for n in 0..6 {
            let under = ("parent_org_unit_id", units[0].as_str());
            made.push(unit(w, &format!("Spare {n}"), under).await);
        }
    }
    go_live::go_live(&w.pool, w.org).await;
    // Somebody once held a right in each idle department, so it is dissolved and not deleted.
    let once = add_user(&w.pool, w.org, &[]).await;
    let role = also_holds(w, once, &["org:view"], "WORKPLACE", &w.wp_a).await;
    for [_, idle] in [&p.here, &p.beside, &p.elsewhere] {
        give(w, once, role.unwrap(), "DEPARTMENT", idle, true).await;
    }
    let mut wrong = Vec::new();
    for (kind, node, reaches_beside) in [
        ("WORKPLACE", &w.wp_a, false),
        ("LEGAL_ENTITY", &w.le_a, true),
    ] {
        for read in [None, Some("hr_basic:view"), Some("org:view")] {
            let who = p.holder(kind, node, read).await;
            // The page is told the same: whoever may read it learns which records are theirs to change.
            let (_, chart) = who.call("GET", "/api/v1/org-structure", None).await;
            for (place, units, empty, person, inside) in [
                ("own", &p.here, empties[0].pop(), &w.a1, true),
                (
                    "the workplace beside",
                    &p.beside,
                    empties[1].pop(),
                    &w.a1,
                    reaches_beside,
                ),
                (
                    "another company",
                    &p.elsewhere,
                    empties[2].pop(),
                    &w.b1,
                    false,
                ),
            ] {
                if read != Some("hr_basic:view") {
                    for unit in units {
                        let told = marks(&chart["entities"]).get(unit).copied();
                        let seen = inside || read.is_some();
                        if told != seen.then_some(inside) {
                            wrong.push(format!(
                                "{kind}, {read:?}, {place}: the chart says {told:?}"
                            ));
                        }
                    }
                }
                let empty = empty.unwrap();
                for (what, status, body) in p.every_write(&who, units, &empty, person).await {
                    let answer = (status, body);
                    if (inside && !status.is_success()) || (!inside && code_of(&answer) != REFUSED)
                    {
                        wrong.push(format!("{kind}, {read:?}, {place}, {what}: {answer:?}"));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}\n{}", wrong.len(), wrong.join("\n"));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_right_over_the_whole_company_changes_every_department(pool: PgPool) {
    let p = in_setup(pool).await;
    let w = &p.w;
    // A department an import left under no workplace: the console itself always asks for a parent.
    let nowhere = unit(w, "Board office", ("workplace_id", &w.wp_a)).await;
    go_live::go_live(&w.pool, w.org).await;
    let mut tx = w.pool.begin().await.unwrap();
    for sql in [
        "SET LOCAL session_replication_role = replica",
        "UPDATE org_unit_revisions SET attributes = attributes - 'parent_id' WHERE attributes->>'name' = 'Board office'",
    ] {
        sqlx::query(sql).execute(&mut *tx).await.unwrap();
    }
    tx.commit().await.unwrap();
    let company = p.holder("TENANT", &w.org.to_string(), None).await;
    let built_in = add_user(&w.pool, w.org, &["EXECUTIVE"]).await;
    let built_in = p.served.signed_in(w, built_in, &["EXECUTIVE"]).await;
    let units = [&p.here[0], &p.beside[0], &p.elsewhere[0], &nowhere];
    for (who, name) in [
        (&p.ops, "ops"),
        (&company, "company"),
        (&built_in, "built-in"),
    ] {
        for (i, unit) in units.iter().enumerate() {
            let answer = p.put_code(who, unit, &format!("{name}-{i}")).await;
            // The one without a parent gets past the right and is stopped by its own missing place.
            let said = match *unit == &nowhere {
                true => (StatusCode::CONFLICT, "org_unit_write_refused"),
                false => (StatusCode::OK, ""),
            };
            assert_eq!(code_of(&answer), said, "{name} {i}: {answer:?}");
        }
    }
    // A department at no workplace belongs to none of the companies.
    for (kind, node) in [("WORKPLACE", &w.wp_a), ("LEGAL_ENTITY", &w.le_a)] {
        let who = p.holder(kind, node, None).await;
        for unit in [nowhere.clone(), Uuid::new_v4().to_string()] {
            let body = json!({ "expected_version": 1, "code": "N-1" });
            let uri = format!("/api/v1/org-structure/units/{unit}/details");
            let answer = who.call("PUT", &uri, Some(body)).await;
            assert_eq!(code_of(&answer), REFUSED, "{kind}: {answer:?}");
        }
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_record_of_a_change_names_its_place_and_so_does_a_refusal(pool: PgPool) {
    let p = places(pool).await;
    let who = p.holder("WORKPLACE", &p.w.wp_a, None).await;
    assert_eq!(p.put_code(&who, &p.here[0], "R-1").await.0, StatusCode::OK);
    assert_eq!(
        code_of(&p.put_code(&who, &p.beside[0], "R-2").await),
        REFUSED
    );
    let named: Vec<(String, bool, bool)> = sqlx::query_as(
        "SELECT action, $3::uuid = ANY(scope_ids), $4::uuid = ANY(scope_ids) FROM audit_events \
         WHERE org_id = $1 AND actor = $2 AND action = ANY($5) ORDER BY occurred_at",
    )
    .bind(p.w.org)
    .bind(who.user.as_uuid())
    .bind(&p.w.wp_a)
    .bind(&p.sibling)
    .bind(["org_unit.setup_details", "command.refused"])
    .fetch_all(&p.w.pool)
    .await
    .unwrap();
    assert_eq!(
        named,
        [
            ("org_unit.setup_details".to_owned(), true, false),
            ("command.refused".to_owned(), false, true)
        ]
    );
}
