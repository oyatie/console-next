// SPDX-License-Identifier: LicenseRef-Proprietary
//! Nobody without a birth date passes for under 60 unseen: while their pension is taken, the run waits for somebody to
//! say so.
use super::overtime_question_open::Desk;
use super::pension_not_insured::{calculate, dates, question};
use super::premiums_by_date::{OWED, taken};
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

type Told = (Option<Uuid>, Option<OffsetDateTime>);

/// The question while it counts: its id, status and who answered it when.
async fn asked(desk: &Desk, run: Uuid) -> Option<(Uuid, String, Told)> {
    sqlx::query_as::<_, (Uuid, String, Option<Uuid>, Option<OffsetDateTime>)>(
        "SELECT id, status, resolved_by, resolved_at FROM payroll_run_exceptions WHERE run_id = $1 \
         AND detail->'birth_date_missing' = 'true' AND detail->'pension_not_insured' IS DISTINCT FROM 'false'",
    )
    .bind(run)
    .fetch_optional(&desk.owner)
    .await
    .unwrap()
    .map(|(id, status, by, at)| (id, status, (by, at)))
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_pension_without_a_birth_date_waits_for_somebody_to_say_under_sixty(pool: PgPool) {
    let (desk, june) = Desk::new(&pool).await;
    calculate(&desk, june, 0, None).await;
    assert_eq!(taken(&desk, june).await.0[0], OWED[0]);
    let (id, status, _) = asked(&desk, june).await.unwrap();
    assert_eq!(status, "OPEN");
    assert!(desk.submit(june).await.is_err());
    let refused = desk.resolve(june, id, "HOLD", "Later").await.unwrap_err();
    assert!(refused.contains("under 60"), "{refused}");
    assert_eq!(
        desk.resolve_all(june, vec![id], "CONFIRM", None).await,
        Ok(())
    );
    calculate(&desk, june, 1, None).await;
    let (_, status, told) = asked(&desk, june).await.unwrap();
    assert_eq!(status, "CONFIRMED");
    assert!(told.0.is_some());
    assert_eq!(desk.submit(june).await, Ok(()));

    // Said once, it stands in the runs of the year with who said it.
    let july = desk.next(june, desk.employee).await;
    calculate(&desk, july, 0, None).await;
    let (_, status, again) = asked(&desk, july).await.unwrap();
    assert_eq!((status.as_str(), again), ("CONFIRMED", told));
    assert_eq!(desk.submit(july).await, Ok(()));

    // The first run of another year asks again.
    let august = desk.next(july, desk.employee).await;
    sqlx::query(
        "UPDATE payroll_draft_runs SET period_start = period_start - 365, period_end = period_end - 365 \
         WHERE id = ANY($1)",
    )
    .bind([june, july].as_slice())
    .execute(&pool)
    .await
    .unwrap();
    calculate(&desk, august, 0, None).await;
    let (id, status, told) = asked(&desk, august).await.unwrap();
    assert_eq!((status.as_str(), told), ("OPEN", (None, None)));

    // A birth date entered since that says 60 or over is not talked away, and the next calculation follows it.
    dates(&pool, desk.employee, Some("1966-05-31"), None).await;
    let refused = desk
        .resolve_all(august, vec![id], "CONFIRM", None)
        .await
        .unwrap_err();
    assert!(refused.contains("60 or over"), "{refused}");
    calculate(&desk, august, 1, None).await;
    assert_eq!(asked(&desk, august).await, None);
    assert_eq!(taken(&desk, august).await.0[0], 0);
    assert_eq!(desk.submit(august).await, Ok(()));
}

/// Nobody is asked whose pension is not taken or whose birth date is on file, and one question makes way for the other.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn only_a_pension_that_is_taken_asks_for_the_birth_date(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    for (revision, (base, birth, pension)) in (0..).zip([
        (Some(0), false, true),
        (None, true, false),
        (Some(0), false, true),
        (Some(3_000_000), true, false),
    ]) {
        calculate(&desk, run, revision, base).await;
        let open = asked(&desk, run).await.map(|(_, status, _)| status);
        assert_eq!(open.as_deref(), birth.then_some("OPEN"), "{base:?}");
        assert_eq!(question(&desk, run).await.is_some(), pension, "{base:?}");
    }
    dates(&pool, desk.employee, Some("1966-06-01"), None).await;
    calculate(&desk, run, 4, None).await;
    assert_eq!(asked(&desk, run).await, None);
    assert_eq!(desk.submit(run).await, Ok(()));
}
