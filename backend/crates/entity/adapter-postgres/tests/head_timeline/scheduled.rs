// SPDX-License-Identifier: LicenseRef-Proprietary
// Scheduled heads: the chart takes them on their day, one can be withdrawn before it starts,
// and a dissolved department ends them.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_scheduled_head_heads_the_chart_once_its_day_comes(owner: PgPool) {
    let u = unit(&owner, "heads-day-comes").await;
    let (a, b, w1, w2) = (
        u.person("a").await,
        u.person("b").await,
        u.person("w1").await,
        u.person("w2").await,
    );
    let (t, d) = (u.today, Duration::days);
    let (unit, workplace) = (HeadTargetKind::OrgUnit, HeadTargetKind::Workplace);
    u.primary(unit, u.unit, a, t - d(30)).await;
    u.primary(unit, u.unit, b, t + d(1)).await;
    u.primary(workplace, u.workplace, w1, t - d(30)).await;
    let ended = u.primary(workplace, u.workplace, w2, t - d(10)).await;
    let end = console_entity_application::EndHeadRequest {
        valid_to: Some((t + d(1)).to_string()),
    };
    u.store
        .end_head_appointment(&cmd(&u.actor), ended, end, Some(port()))
        .await
        .unwrap();
    assert_eq!(u.chart_heads().await, (Some(a), Some(w2)));

    // Two days on, B has started and W2's term is over; the legacy columns never moved.
    u.days_pass(2).await;
    assert_eq!(u.legacy_unit_head().await, Some(a.to_string()));
    assert_eq!(u.chart_heads().await, (Some(b), None));

    // A code edit sends back the head the chart shows and keeps B.
    let version: i32 = sqlx::query_scalar(
        "SELECT max(version)::int4 FROM org_unit_revisions WHERE org_unit_id = $1",
    )
    .bind(u.unit)
    .fetch_one(&owner)
    .await
    .unwrap();
    let details = OrgSetupOp::SetDetails {
        org_unit_id: Some(u.unit),
        expected_version: Some(version),
        code: Some("OPS-2".into()),
        head_employee_id: u.chart_heads().await.0,
    };
    u.store
        .apply_org_setup_batch(&cmd(&u.actor), vec![details], port())
        .await
        .unwrap();
    assert_eq!(u.heads_on(unit, u.unit, t).await, vec![b]);
    assert_eq!(u.chart_heads().await, (Some(b), None));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_scheduled_head_is_withdrawn_before_it_starts(owner: PgPool) {
    let u = unit(&owner, "heads-withdrawn").await;
    let (a, b, c) = (
        u.person("a").await,
        u.person("b").await,
        u.person("c").await,
    );
    let kind = HeadTargetKind::OrgUnit;
    let (t, d) = (u.today, Duration::days);
    let a_id = u.primary(kind, u.unit, a, t - d(30)).await;
    let b_id = u.primary(kind, u.unit, b, t + d(30)).await;
    let c_id = u.primary(kind, u.unit, c, t + d(60)).await;
    // Ending a head that has not started, with no date, withdraws it; twice changes nothing.
    for _ in 0..2 {
        let withdraw = console_entity_application::EndHeadRequest { valid_to: None };
        let withdrawn = u
            .store
            .end_head_appointment(&cmd(&u.actor), b_id, withdraw, Some(port()))
            .await
            .unwrap();
        assert_eq!(withdrawn.superseded_by, Some(b_id), "never takes effect");
        assert_eq!(u.row(a_id).await, (Some(t + d(59)), Some(c_id)));
    }
    assert_eq!(u.heads_on(kind, u.unit, t + d(30)).await, vec![a]);
    assert_eq!(u.heads_on(kind, u.unit, t + d(60)).await, vec![c]);
    assert_eq!(u.legacy_unit_head().await, Some(a.to_string()));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_dissolved_department_leaves_no_head_in_office(owner: PgPool) {
    let u = unit(&owner, "heads-dissolved").await;
    // The heads belong to another department, so this one has nobody to move out first.
    let home = u
        .store
        .apply_org_setup_batch(
            &cmd(&u.actor),
            vec![under_workplace("b", "Home", u.workplace)],
            port(),
        )
        .await
        .unwrap()
        .units[0]
        .org_unit_id;
    let at = (u.entity, u.workplace, home);
    let a = person(&u.owner, &u.store, &u.actor, at, "a").await;
    let b = person(&u.owner, &u.store, &u.actor, at, "b").await;
    let (t, d) = (u.today, Duration::days);
    let kind = HeadTargetKind::OrgUnit;
    let a_id = u.primary(kind, u.unit, a, t - d(30)).await;
    let b_id = u.primary(kind, u.unit, b, t + d(30)).await;
    let version: i32 = sqlx::query_scalar(
        "SELECT max(version)::int4 FROM org_unit_revisions WHERE org_unit_id = $1",
    )
    .bind(u.unit)
    .fetch_one(&owner)
    .await
    .unwrap();
    let dissolve = OrgSetupOp::Dissolve {
        org_unit_id: Some(u.unit),
        expected_version: Some(version),
    };
    let batch = u
        .store
        .apply_org_setup_batch(&cmd(&u.actor), vec![dissolve], port())
        .await
        .unwrap()
        .batch_id;
    assert_eq!(u.row(a_id).await, (Some(t - d(1)), Some(b_id)));
    assert_eq!(
        u.row(b_id).await.1,
        Some(b_id),
        "the scheduled head never starts"
    );
    assert!(u.heads_on(kind, u.unit, t).await.is_empty());
    assert!(u.heads_on(kind, u.unit, t + d(30)).await.is_empty());
    // Undoing the dissolution brings the department back with the head it had.
    u.store
        .undo_org_setup_batch(&cmd(&u.actor), batch, port())
        .await
        .unwrap();
    assert_eq!(u.chart_heads().await.0, Some(a));
}
