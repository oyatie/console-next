// SPDX-License-Identifier: LicenseRef-Proprietary
// The dated chart: before a department's first appointment its head is the one its own record
// held on the date; from that appointment on, the appointments decide. A workplace keeps no dated
// head of its own, so before its first appointment it has none.

impl Unit {
    /// The department's head on the chart as of `on`.
    async fn chart_head_on(&self, on: Date) -> Option<Uuid> {
        fn find(nodes: &[OrgStructureNode], id: Uuid) -> Option<&OrgStructureNode> {
            nodes
                .iter()
                .find_map(|n| (n.id == id).then_some(n).or_else(|| find(&n.children, id)))
        }
        let read = ReadOptions {
            as_of: Some(on),
            known_at: None,
        };
        let chart = self
            .store
            .org_structure_at(&self.actor, read)
            .await
            .unwrap();
        find(&chart.entities, self.unit)
            .unwrap()
            .head
            .as_ref()
            .map(|h| h.employee_id)
    }

    /// The workplace's head in the entity read as of `on`.
    async fn workplace_head_on(&self, on: Date) -> Option<Uuid> {
        let read = ReadOptions {
            as_of: Some(on),
            known_at: None,
        };
        let entity = self
            .store
            .get_entity_at(&self.actor, self.entity, true, read)
            .await
            .unwrap();
        let workplace = entity.workplaces.iter().find(|w| w.id == self.workplace);
        workplace.unwrap().head.as_ref().map(|h| h.employee_id)
    }

    /// Records a revision of the department dated `from`: its latest attributes with `patch`.
    async fn revise(&self, from: Date, patch: serde_json::Value) {
        let mut patch = patch;
        patch["effective_from"] = serde_json::json!(from.to_string());
        sqlx::query(
            "INSERT INTO org_unit_revisions \
             (org_id, org_unit_id, version, command_id, actor_id, payload_digest, attributes, receipt) \
             SELECT org_id, org_unit_id, version + 1, gen_random_uuid(), actor_id, sha256('x'), \
                    attributes || $2, '{}'::jsonb \
             FROM org_unit_revisions WHERE org_unit_id = $1 ORDER BY version DESC LIMIT 1",
        )
        .bind(self.unit)
        .bind(patch)
        .execute(&self.owner)
        .await
        .unwrap();
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn before_the_first_appointment_the_chart_shows_the_head_the_record_held(owner: PgPool) {
    let u = unit(&owner, "heads-dated-chart").await;
    let (x, a) = (u.person("x").await, u.person("a").await);
    let (t, d) = (u.today, Duration::days);
    // The record names X from T+10 and A from T+40; only A has an appointment, as the backfill
    // seeds the newest revision's head alone.
    let head = |emp: Uuid, since: Date| serde_json::json!({ "head_employee_id": emp.to_string(), "head_since": since.to_string() });
    u.revise(t + d(10), head(x, t + d(10))).await;
    u.revise(t + d(40), head(a, t + d(40))).await;
    u.primary(HeadTargetKind::OrgUnit, u.unit, a, t + d(40))
        .await;
    assert_eq!(u.chart_head_on(t + d(20)).await, Some(x));
    assert_eq!(u.chart_head_on(t + d(40)).await, Some(a));
    assert_eq!(u.chart_head_on(t + d(90)).await, Some(a));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_head_whose_appointment_a_rename_dated_still_heads_the_chart_before_it(owner: PgPool) {
    let u = unit(&owner, "heads-rename-dated").await;
    let x = u.person("x").await;
    let (t, d) = (u.today, Duration::days);
    // X heads from T+10 with no head date; a rename on T+40 is the newest revision, so the
    // backfill dates X's appointment from it.
    u.revise(
        t + d(10),
        serde_json::json!({ "head_employee_id": x.to_string() }),
    )
    .await;
    u.revise(t + d(40), serde_json::json!({ "name": "Operations" }))
        .await;
    u.primary(HeadTargetKind::OrgUnit, u.unit, x, t + d(40))
        .await;
    assert_eq!(u.chart_head_on(t + d(20)).await, Some(x));
    assert_eq!(u.chart_head_on(t + d(50)).await, Some(x));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_workplace_shows_no_head_before_its_first_appointment(owner: PgPool) {
    let u = unit(&owner, "heads-workplace-before-first").await;
    let joined = d(2025, 7, 1);
    let b = u.hired("b", joined).await;
    // A workplace with no head gets B through the old head screen: in setup, from the day B joined.
    let head = SetWorkplaceHead {
        head_employee_id: Some(b),
    };
    u.store
        .set_workplace_head(&cmd(&u.actor), u.workplace, head)
        .await
        .unwrap();
    assert_eq!(u.workplace_head_on(u.today).await, Some(b));
    assert_eq!(u.workplace_head_on(joined).await, Some(b));
    // A workplace keeps no dated head of its own, so earlier dates show none, not today's head.
    assert_eq!(u.workplace_head_on(d(2025, 6, 1)).await, None);
}
