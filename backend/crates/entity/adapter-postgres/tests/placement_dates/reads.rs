// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use sqlx::postgres::PgPoolOptions;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_bound_initial_placement_and_a_scheduled_move_keep_their_as_of_dates(owner: PgPool) {
    let w = world(&owner, "2000-03-02", "2001-05-01").await;
    let person = employee(&owner, &w.actor).await;
    let hired = Date::from_calendar_date(2016, Month::March, 2).unwrap();
    let effective = Date::from_calendar_date(2099, Month::November, 1).unwrap();
    w.store
        .bind_assignment(&cmd(&w.actor), bind(person, &w, hired))
        .await
        .unwrap();
    let mut tx = owner.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(w.actor.org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    move_in_tx(
        tx.as_mut(),
        write(&w.actor, person),
        MoveTarget {
            legal_entity_id: w.entity,
            workplace_id: w.source,
            group_transfer_id: None,
        },
        effective,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    for (on, target, source) in [
        (hired.previous_day().unwrap(), 0, 0),
        (hired, 1, 0),
        (effective.previous_day().unwrap(), 1, 0),
        (effective, 0, 1),
    ] {
        let records = w
            .store
            .list_entities_at(
                &w.actor,
                false,
                ReadOptions {
                    as_of: Some(on),
                    known_at: None,
                },
            )
            .await
            .unwrap();
        for (workplace, expected) in [(w.target, target), (w.source, source)] {
            let actual = records
                .iter()
                .flat_map(|e| &e.workplaces)
                .find(|p| p.id == workplace)
                .unwrap();
            assert_eq!(actual.headcount, expected, "workplace {workplace} at {on}");
        }
    }
}

async fn old_assignment(owner: &PgPool, w: &World) -> Uuid {
    let p = employee(owner, &w.actor).await;
    let mut tx = owner.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO employment_assignments (org_id,employee_id,legal_entity_id,workplace_id, \
         valid_from,cause,actor_id,command_id) VALUES ($1,$2,$3,$4,'2016-03-02','HIRE',$5,$6)",
    )
    .bind(*w.actor.org.as_uuid())
    .bind(p)
    .bind(w.entity)
    .bind(w.target)
    .bind(*w.actor.user.as_uuid())
    .bind(Uuid::new_v4())
    .execute(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    p
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn old_placements_count_only_from_the_workplace_opening_date(owner: PgPool) {
    let w = world(&owner, "2020-03-02", "2020-05-01").await;
    old_assignment(&owner, &w).await;
    let opening = Date::from_calendar_date(2020, Month::May, 1).unwrap();
    for (on, expected) in [(opening.previous_day().unwrap(), 0), (opening, 1)] {
        let q = ReadOptions {
            as_of: Some(on),
            known_at: None,
        };
        let chart = w.store.org_structure_at(&w.actor, q).await.unwrap();
        assert_eq!(
            chart.entities.iter().map(|e| e.headcount).sum::<i64>(),
            expected
        );
        let records = w.store.list_entities_at(&w.actor, false, q).await.unwrap();
        let workplace = records
            .iter()
            .flat_map(|e| &e.workplaces)
            .find(|wp| wp.id == w.target)
            .unwrap();
        assert_eq!(workplace.headcount, expected, "workplace at {on}");
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_chart_before_the_first_entity_has_no_records_or_people(owner: PgPool) {
    let w = world(&owner, "2020-03-02", "2020-05-01").await;
    old_assignment(&owner, &w).await;
    let chart = w
        .store
        .org_structure_at(
            &w.actor,
            ReadOptions {
                as_of: Some(Date::from_calendar_date(2020, Month::March, 1).unwrap()),
                known_at: None,
            },
        )
        .await
        .unwrap();
    assert!(chart.entities.is_empty(), "{:?}", chart.entities);
    assert!(chart.unplaced.is_empty());
    assert_eq!(chart.entity_unknown_headcount, Some(0));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_import_clamped_to_opening_does_not_become_unplaced_before_opening(owner: PgPool) {
    let w = world(&owner, "2020-03-02", "2020-05-01").await;
    let person = employee(&owner, &w.actor).await;
    let opening = Date::from_calendar_date(2020, Month::May, 1).unwrap();
    hire(&owner, &w.actor, person, w.target, opening)
        .await
        .unwrap();
    for on in [
        Date::from_calendar_date(2020, Month::March, 1).unwrap(),
        opening.previous_day().unwrap(),
        opening,
    ] {
        let chart = w
            .store
            .org_structure_at(
                &w.actor,
                ReadOptions {
                    as_of: Some(on),
                    known_at: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(
            chart.entities.iter().map(|e| e.headcount).sum::<i64>()
                + chart.entity_unknown_headcount.unwrap_or_default(),
            i64::from(on >= opening),
            "the original seniority date must not create a placement before {opening}: {on}",
        );
    }
}

/// One runtime connection that counts the database functions it runs.
async fn counting_connection(owner: &PgPool) -> PgPool {
    PgPoolOptions::new()
        .max_connections(1)
        .after_connect(|conn, _| {
            Box::pin(async move {
                sqlx::raw_sql("SET track_functions = 'all'; SET ROLE console_rt")
                    .execute(conn)
                    .await
                    .map(drop)
            })
        })
        .connect_with(owner.connect_options().as_ref().clone())
        .await
        .unwrap()
}

/// How often a workplace's opening has been worked out on `counted` so far.
async fn openings_worked_out(owner: &PgPool, counted: &PgPool) -> i64 {
    // Only the test's session user may publish the counts at once.
    sqlx::raw_sql("RESET ROLE; SELECT pg_stat_force_next_flush(); SET ROLE console_rt")
        .execute(counted)
        .await
        .unwrap();
    sqlx::query_scalar(
        "SELECT COALESCE(sum(calls), 0)::bigint FROM pg_stat_user_functions \
         WHERE funcname = 'entity_workplace_opens_on'",
    )
    .fetch_one(owner)
    .await
    .unwrap()
}

/// Each time costs a read of the workplace's placements: once per person, the pages of a company
/// with 2,000 people took seconds.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_opening_is_worked_out_per_workplace_however_many_people_are_there(owner: PgPool) {
    let w = world(&owner, "2020-03-02", "2020-05-01").await;
    let counted = counting_connection(&owner).await;
    let store = PgEntityStore::new(counted.clone());
    let mut worked_out = Vec::new();
    for (joining, people) in [(1, 1), (9, 10)] {
        for _ in 0..joining {
            old_assignment(&owner, &w).await;
        }
        let before = openings_worked_out(&owner, &counted).await;
        let q = ReadOptions::default();
        let records = store.list_entities_at(&w.actor, false, q).await.unwrap();
        let chart = store.org_structure_at(&w.actor, q).await.unwrap();
        let listed = records.iter().flat_map(|e| &e.workplaces);
        assert_eq!(listed.map(|p| p.headcount).sum::<i64>(), people);
        assert_eq!(chart.entities[0].headcount, people);
        worked_out.push(openings_worked_out(&owner, &counted).await - before);
    }
    assert!(worked_out[0] > 0, "nothing was counted");
    assert_eq!(worked_out[0], worked_out[1], "for one person and for ten");
}

/// The most times one step over `table` ran, in an executed plan.
fn passes(node: &serde_json::Value, table: &str) -> Option<i64> {
    let below = node["Plans"].as_array().into_iter().flatten();
    let most = below.filter_map(|child| passes(child, table)).max();
    if most.is_none() && node["Relation Name"] != table {
        return None;
    }
    most.max(node["Actual Loops"].as_i64())
}

/// The executed plan of the headcount statement that the legal entity list sends, today.
async fn headcount_plan(owner: &PgPool, w: &World) -> serde_json::Value {
    let one = counting_connection(owner).await;
    let store = PgEntityStore::new(one.clone());
    store
        .list_entities_at(&w.actor, false, ReadOptions::default())
        .await
        .unwrap();
    // The statement the store just sent, still prepared on its connection.
    let sent: String = sqlx::query_scalar(
        "SELECT name FROM pg_prepared_statements WHERE statement LIKE '%first_assignments%'",
    )
    .fetch_one(&one)
    .await
    .unwrap();
    let mut tx = one.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(w.actor.org.as_uuid().to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    let mut plan: serde_json::Value = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "EXPLAIN (ANALYZE, TIMING OFF, FORMAT JSON) EXECUTE {sent}(entity_today(), NULL)"
    )))
    .fetch_one(tx.as_mut())
    .await
    .unwrap();
    plan[0]["Plan"].take()
}

/// Right after a first import the tables have no statistics: the planner then expects one person,
/// and would put every placement in order again for each of 2,000.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn placements_are_put_in_order_once_before_any_statistics(owner: PgPool) {
    let w = world(&owner, "2020-03-02", "2020-05-01").await;
    for _ in 0..10 {
        old_assignment(&owner, &w).await;
    }
    let plan = headcount_plan(&owner, &w).await;
    assert_eq!(plan["Actual Rows"].as_f64(), Some(10.0));
    assert_eq!(passes(&plan, "employment_assignments"), Some(1));
}

/// Someone placed as in [`old_assignment`], with an employment record in three versions.
async fn recorded_employee(owner: &PgPool, w: &World) {
    let p = old_assignment(owner, w).await;
    let mut tx = owner.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "WITH b AS (INSERT INTO employment_source_bindings \
           (org_id, employee_id, employment_id, actor_id, payload_digest) \
           VALUES ($1, $2, gen_random_uuid(), $3, decode(repeat('ab', 32), 'hex')) RETURNING *) \
         INSERT INTO employment_revisions (org_id, employment_id, version, command_id, actor_id, \
           payload_digest, valid_from, attributes, receipt) \
         SELECT org_id, employment_id, v, gen_random_uuid(), actor_id, payload_digest, \
           TIMESTAMPTZ '2020-03-02' + v * INTERVAL '1 year', '{}', '{}' \
         FROM b, generate_series(1, 3) v",
    )
    .bind(*w.actor.org.as_uuid())
    .bind(p)
    .bind(*w.actor.user.as_uuid())
    .execute(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// The statistics know a small company only; a bigger one was added since. The planner still
/// expects one person there, and would read every employment record again for each of them.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn employment_records_are_read_once_on_a_smaller_companys_statistics(owner: PgPool) {
    let small = world(&owner, "2020-03-02", "2020-05-01").await;
    recorded_employee(&owner, &small).await;
    sqlx::query("ANALYZE").execute(&owner).await.unwrap();
    let w = world(&owner, "2020-03-02", "2020-05-01").await;
    for _ in 0..10 {
        recorded_employee(&owner, &w).await;
    }
    let plan = headcount_plan(&owner, &w).await;
    assert_eq!(plan["Actual Rows"].as_f64(), Some(10.0));
    for table in [
        "employment_source_bindings",
        "employment_revisions",
        "employment_assignments",
    ] {
        assert_eq!(passes(&plan, table), Some(1), "{table}");
    }
}
