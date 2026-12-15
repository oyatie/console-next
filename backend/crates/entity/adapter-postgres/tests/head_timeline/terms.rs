// SPDX-License-Identifier: LicenseRef-Proprietary
// Terms: withdrawing a successor gives the head it cut short its own end back, an end never
// reopens or extends a term, an unchanged legacy head is recorded again once their term is
// over, and an appointment reads the department only once it holds the department's lock.

impl Unit {
    async fn appoint(
        &self,
        kind: HeadTargetKind,
        target: Uuid,
        emp: Uuid,
        role: HeadRole,
        from: Date,
        to: Option<Date>,
    ) -> Uuid {
        let request = AppointHeadRequest {
            employee_id: emp,
            head_role: role,
            valid_from: Some(from.to_string()),
            valid_to: to.map(|d| d.to_string()),
            acting_for_appointment_id: None,
            note: None,
        };
        self.store
            .appoint_head(&cmd(&self.actor), kind, target, request, Some(port()))
            .await
            .unwrap()
            .id
    }

    async fn end(
        &self,
        id: Uuid,
        on: Option<Date>,
    ) -> Result<
        console_entity_application::OrgUnitHeadAppointment,
        console_entity_adapter_postgres::PgEntityError,
    > {
        let end = console_entity_application::EndHeadRequest {
            valid_to: on.map(|d| d.to_string()),
        };
        self.store
            .end_head_appointment(&cmd(&self.actor), id, end, Some(port()))
            .await
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn withdrawing_a_successor_gives_the_head_it_cut_short_its_own_end_back(owner: PgPool) {
    let u = unit(&owner, "heads-withdraw-restores").await;
    let (a, b, e, f) = (
        u.person("a").await,
        u.person("b").await,
        u.person("e").await,
        u.person("f").await,
    );
    let (t, d) = (u.today, Duration::days);
    let (unit, workplace) = (HeadTargetKind::OrgUnit, HeadTargetKind::Workplace);
    // An open-ended head, and a successor with its own end date, withdrawn before it starts.
    let a_id = u.primary(unit, u.unit, a, t - d(30)).await;
    let b_id = u
        .appoint(
            unit,
            u.unit,
            b,
            HeadRole::Primary,
            t + d(30),
            Some(t + d(60)),
        )
        .await;
    assert_eq!(u.row(a_id).await, (Some(t + d(29)), Some(b_id)));
    u.end(b_id, None).await.unwrap();
    assert_eq!(u.row(a_id).await, (None, None), "open-ended again");
    assert_eq!(u.heads_on(unit, u.unit, t + d(90)).await, vec![a]);
    // A head due to retire on T+60, and an open-ended successor from T+30, withdrawn.
    let e_id = u.primary(workplace, u.workplace, e, t - d(30)).await;
    u.end(e_id, Some(t + d(60))).await.unwrap();
    let f_id = u.primary(workplace, u.workplace, f, t + d(30)).await;
    assert_eq!(u.row(e_id).await, (Some(t + d(29)), Some(f_id)));
    u.end(f_id, None).await.unwrap();
    assert_eq!(
        u.row(e_id).await,
        (Some(t + d(60)), None),
        "its own end back"
    );
    assert_eq!(u.heads_on(workplace, u.workplace, t + d(60)).await, vec![e]);
    assert!(
        u.heads_on(workplace, u.workplace, t + d(61))
            .await
            .is_empty()
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_end_never_reopens_or_extends_a_term(owner: PgPool) {
    let u = unit(&owner, "heads-end-bounds").await;
    let (a, c) = (u.person("a").await, u.person("c").await);
    let (t, d) = (u.today, Duration::days);
    let kind = HeadTargetKind::OrgUnit;
    // A co-head whose term ended ten days ago: no end, on any day, brings it back.
    let c_id = u
        .appoint(kind, u.unit, c, HeadRole::CoHead, t - d(30), None)
        .await;
    u.end(c_id, Some(t - d(10))).await.unwrap();
    for on in [None, Some(t), Some(t + d(100))] {
        let refused = code(u.end(c_id, on).await.unwrap_err());
        assert_eq!(refused.0, "head_appointment_ended", "{on:?}");
    }
    assert_eq!(u.row(c_id).await, (Some(t - d(10)), None));
    // A head in office until T+30: a later end is refused, an earlier one is taken.
    let a_id = u.primary(kind, u.unit, a, t - d(30)).await;
    u.end(a_id, Some(t + d(30))).await.unwrap();
    let later = code(u.end(a_id, Some(t + d(40))).await.unwrap_err());
    assert_eq!(
        later.1,
        vec![("valid_to".to_owned(), "valid_to_after_current_end")]
    );
    assert_eq!(u.row(a_id).await, (Some(t + d(30)), None));
    u.end(a_id, Some(t + d(20))).await.unwrap();
    assert_eq!(u.row(a_id).await, (Some(t + d(20)), None));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_unchanged_legacy_head_out_of_office_today_is_recorded_again(owner: PgPool) {
    let u = unit(&owner, "heads-legacy-resave").await;
    let w = u.person("w").await;
    let t = u.today;
    let kind = HeadTargetKind::Workplace;
    let set = |emp: Option<Uuid>| {
        let (store, actor, wp) = (u.store.clone(), cmd(&u.actor), u.workplace);
        async move {
            let head = SetWorkplaceHead {
                head_employee_id: emp,
            };
            store.set_workplace_head(&actor, wp, head).await.unwrap();
        }
    };
    set(Some(w)).await;
    // W's term is ended today, so the legacy column keeps W; a day passes.
    let w_id: Uuid = sqlx::query_scalar(
        "SELECT id FROM org_unit_head_appointments WHERE target_id = $1 AND employee_id = $2",
    )
    .bind(u.workplace)
    .bind(w)
    .fetch_one(&u.owner)
    .await
    .unwrap();
    u.end(w_id, Some(t)).await.unwrap();
    u.days_pass(1).await;
    sqlx::query("UPDATE workplaces SET head_since = head_since - 1 WHERE id = $1")
        .bind(u.workplace)
        .execute(&u.owner)
        .await
        .unwrap();
    assert!(u.heads_on(kind, u.workplace, t).await.is_empty());
    // The old head screen saves W again: W heads the workplace from today, and the term that
    // ended yesterday stays as it was.
    set(Some(w)).await;
    assert_eq!(u.heads_on(kind, u.workplace, t).await, vec![w]);
    assert_eq!(u.row(w_id).await, (Some(t - Duration::days(1)), None));
    assert_eq!(u.chart_heads().await.1, Some(w));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_appointment_reads_the_department_only_after_a_queued_write(owner: PgPool) {
    let u = unit(&owner, "heads-lock-first").await;
    let a = u.person("a").await;
    // Another writer holds the department's lock and renames it.
    let mut held = owner.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('org_unit:' || $1::text, 0))")
        .bind(u.unit)
        .execute(&mut *held)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO org_unit_revisions \
         (org_id, org_unit_id, version, command_id, actor_id, payload_digest, attributes, receipt) \
         SELECT org_id, org_unit_id, version + 1, gen_random_uuid(), actor_id, sha256('x'), \
                attributes || '{\"name\": \"Renamed\"}'::jsonb, '{}'::jsonb \
         FROM org_unit_revisions WHERE org_unit_id = $1 ORDER BY version DESC LIMIT 1",
    )
    .bind(u.unit)
    .execute(&mut *held)
    .await
    .unwrap();
    let commit = async {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        held.commit().await.unwrap();
    };
    let ((), _) = tokio::join!(
        commit,
        u.primary(HeadTargetKind::OrgUnit, u.unit, a, u.today)
    );
    // The head's revision builds on the rename, not on what the department was before it.
    let latest: (Option<String>, Option<String>) = sqlx::query_as(
        "SELECT attributes->>'name', attributes->>'head_employee_id' FROM org_unit_revisions \
         WHERE org_unit_id = $1 ORDER BY version DESC LIMIT 1",
    )
    .bind(u.unit)
    .fetch_one(&owner)
    .await
    .unwrap();
    assert_eq!(latest, (Some("Renamed".into()), Some(a.to_string())));
}
