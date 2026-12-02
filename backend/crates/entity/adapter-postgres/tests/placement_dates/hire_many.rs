// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_entity_adapter_postgres::employment_hire::hire_all_in_tx;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn hiring_many_places_each_unplaced_person_once_from_the_later_of_hire_and_opening(
    owner: PgPool,
) {
    let w = world(&owner, "2020-01-02", "2021-06-01").await;
    let day = |year, month, day| Date::from_calendar_date(year, month, day).unwrap();
    let (placed, hired, early, shut) = (
        employee(&owner, &w.actor).await,
        employee(&owner, &w.actor).await,
        employee(&owner, &w.actor).await,
        employee(&owner, &w.actor).await,
    );
    hire(
        &owner,
        &w.actor,
        placed,
        w.target,
        day(2022, Month::January, 3),
    )
    .await
    .unwrap();
    // A closed workplace takes nobody.
    sqlx::query("UPDATE workplaces SET closed_on = DATE '2024-01-01' WHERE id = $1")
        .bind(w.source)
        .execute(&owner)
        .await
        .unwrap();
    let mut tx = owner.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(w.actor.org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    let on = day(2023, Month::January, 2);
    let mut written = hire_all_in_tx(
        tx.as_mut(),
        *w.actor.org.as_uuid(),
        *w.actor.user.as_uuid(),
        &[
            (placed, w.target, on),
            (hired, w.target, on),
            (early, w.target, day(2019, Month::May, 1)),
            (shut, w.source, on),
        ],
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    written.sort();
    let mut expected: Vec<(Uuid, Uuid, Date)> = sqlx::query_as(
        "SELECT employee_id, id, valid_from FROM employment_assignments \
         WHERE org_id = $1 AND employee_id = ANY($2) AND superseded_at IS NULL",
    )
    .bind(*w.actor.org.as_uuid())
    .bind([hired, early])
    .fetch_all(&owner)
    .await
    .unwrap();
    expected.sort();
    // The person already placed keeps their one assignment; one hired before the workplace opened starts at its opening.
    assert_eq!(
        written,
        expected
            .iter()
            .map(|(e, a, _)| (*e, *a))
            .collect::<Vec<_>>()
    );
    let starts: Vec<Date> = expected.iter().map(|(_, _, from)| *from).collect();
    let mut want = [(hired, on), (early, day(2021, Month::June, 1))];
    want.sort();
    assert_eq!(starts, want.map(|(_, from)| from));
    let live: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM employment_assignments WHERE org_id = $1 AND employee_id = $2",
    )
    .bind(*w.actor.org.as_uuid())
    .bind(placed)
    .fetch_one(&owner)
    .await
    .unwrap();
    assert_eq!(live, 1);
}
