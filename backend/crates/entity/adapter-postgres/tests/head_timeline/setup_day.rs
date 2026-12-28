// SPDX-License-Identifier: LicenseRef-Proprietary
// Heads entered during setup: in office from the later of the place's first day and their own
// start, whatever day they were typed; entering another, clearing and undoing correct the entry.

fn d(y: i32, m: u8, day: u8) -> Date {
    Date::from_calendar_date(y, time::Month::try_from(m).unwrap(), day).unwrap()
}

/// Who, from which day, until which.
type Term = (Uuid, Date, Option<Date>);

impl Unit {
    /// A person who started on `hired`.
    async fn hired(&self, key: &str, hired: Date) -> Uuid {
        let id = self.person(key).await;
        sqlx::query("UPDATE employees SET hire_date = $2, hire_on = $3 WHERE id = $1")
            .bind(id)
            .bind(hired.to_string())
            .bind(hired)
            .execute(&self.owner)
            .await
            .unwrap();
        id
    }

    /// A department under the workplace that starts on `from`.
    async fn started(&mut self, from: Date) {
        let ops = vec![under_workplace("b", "Line", self.workplace)];
        let made = self
            .store
            .apply_org_setup_batch_on(&cmd(&self.actor), ops, Some(from), port())
            .await
            .unwrap();
        self.unit = made.units[0].org_unit_id;
    }

    /// Sets the department's head as the drawer does: no date is asked. Gives the batch.
    async fn set_head(&self, head: Option<Uuid>) -> Uuid {
        self.set_head_on(head, None).await
    }

    async fn set_head_on(&self, head: Option<Uuid>, on: Option<Date>) -> Uuid {
        let version: i64 = sqlx::query_scalar(
            "SELECT max(version) FROM org_unit_revisions WHERE org_unit_id = $1",
        )
        .bind(self.unit)
        .fetch_one(&self.owner)
        .await
        .unwrap();
        let details = OrgSetupOp::SetDetails {
            org_unit_id: Some(self.unit),
            expected_version: Some(i32::try_from(version).unwrap()),
            code: None,
            head_employee_id: head,
        };
        self.store
            .apply_org_setup_batch_on(&cmd(&self.actor), vec![details], on, port())
            .await
            .unwrap()
            .batch_id
    }

    async fn set_workplace_head(&self, head: Uuid) {
        let set = SetWorkplaceHead {
            head_employee_id: Some(head),
        };
        self.store
            .set_workplace_head(&cmd(&self.actor), self.workplace, set)
            .await
            .unwrap();
    }

    /// The day the workplace itself names, and its PRIMARY terms.
    async fn workplace_terms(&self) -> (Option<Date>, Vec<Term>) {
        let since = sqlx::query_scalar("SELECT head_since FROM workplaces WHERE id = $1")
            .bind(self.workplace)
            .fetch_one(&self.owner)
            .await
            .unwrap();
        (since, self.terms_of(self.workplace).await)
    }

    /// The department's PRIMARY terms and the day the record itself names.
    async fn terms(&self) -> (Vec<Term>, Option<String>) {
        let since = sqlx::query_scalar(
            "SELECT attributes->>'head_since' FROM org_unit_revisions \
             WHERE org_unit_id = $1 ORDER BY version DESC LIMIT 1",
        )
        .bind(self.unit)
        .fetch_one(&self.owner)
        .await
        .unwrap();
        (self.terms_of(self.unit).await, since)
    }

    /// Every PRIMARY term of the target that takes effect, by its first day.
    async fn terms_of(&self, target: Uuid) -> Vec<Term> {
        sqlx::query_as(
            "SELECT employee_id, valid_from, valid_to FROM org_unit_head_appointments \
             WHERE target_id = $1 AND superseded_by IS DISTINCT FROM id ORDER BY valid_from",
        )
        .bind(target)
        .fetch_all(&self.owner)
        .await
        .unwrap()
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_head_entered_during_setup_took_office_with_the_later_start(owner: PgPool) {
    let mut u = unit(&owner, "heads-setup-day").await;
    let (opened, joined) = (d(2022, 3, 2), d(2024, 5, 7));
    u.started(opened).await;
    let old = u.hired("old", d(2012, 1, 2)).await;
    let new = u.hired("new", joined).await;
    let since = |head: Uuid, on: Date| (vec![(head, on, None)], Some(on.to_string()));

    u.set_head(Some(old)).await;
    assert_eq!(
        u.terms().await,
        since(old, opened),
        "the department's start"
    );
    let second = u.set_head(Some(new)).await;
    assert_eq!(
        u.terms().await,
        since(new, joined),
        "their own start; the first entry was a mistake"
    );
    assert_eq!(u.chart_heads().await.0, Some(new));

    u.store
        .undo_org_setup_batch(&cmd(&u.actor), second, port())
        .await
        .unwrap();
    assert_eq!(u.terms().await, since(old, opened), "undone");
    assert_eq!(u.chart_heads().await.0, Some(old));

    let cleared = u.set_head(None).await;
    assert_eq!(u.terms().await, (vec![], None), "cleared: never in office");
    assert_eq!(u.chart_heads().await.0, None);
    u.store
        .undo_org_setup_batch(&cmd(&u.actor), cleared, port())
        .await
        .unwrap();
    assert_eq!(u.terms().await, since(old, opened));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_made_with_its_head_starts_them_with_it_or_with_their_job(owner: PgPool) {
    let mut u = unit(&owner, "heads-setup-create").await;
    let joined = d(2024, 5, 7);
    let new = u.hired("new", joined).await;
    let mut line = under_workplace("b", "Line", u.workplace);
    if let OrgSetupOp::Create {
        head_employee_id, ..
    } = &mut line
    {
        *head_employee_id = Some(new);
    }
    let made = u
        .store
        .apply_org_setup_batch_on(&cmd(&u.actor), vec![line], Some(d(2022, 3, 2)), port())
        .await
        .unwrap();
    u.unit = made.units[0].org_unit_id;
    assert_eq!(
        u.terms().await,
        (vec![(new, joined, None)], Some(joined.to_string()))
    );
}

/// Terms given their own dates stand: an entry without a date starts after them, and one who is in
/// office already keeps their own first day.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_head_entered_without_a_date_leaves_dated_terms_alone(owner: PgPool) {
    let mut u = unit(&owner, "heads-setup-dated").await;
    u.started(d(2022, 3, 2)).await;
    let kind = HeadTargetKind::OrgUnit;
    let a = u.hired("a", d(2012, 1, 2)).await;
    let b = u.hired("b", d(2012, 1, 2)).await;
    let a_id = u.primary(kind, u.unit, a, d(2022, 6, 1)).await;
    u.end(a_id, Some(d(2023, 5, 31))).await.unwrap();

    u.set_head(Some(b)).await;
    let dated = (a, d(2022, 6, 1), Some(d(2023, 5, 31)));
    let next = (b, d(2023, 6, 1), None);
    assert_eq!(u.terms().await.0, vec![dated, next]);
    u.set_head(Some(b)).await;
    assert_eq!(
        u.terms().await.0,
        vec![dated, next],
        "saved again unchanged"
    );
}

/// A head recorded with their own first day held the place: another entered without a date follows
/// them from the day of the entry, and undoing or clearing never says they were not in office.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_head_recorded_with_their_own_date_is_followed_not_taken_back(owner: PgPool) {
    let dated = d(2023, 1, 2);
    // Appointed with a date, or named in a dated change of the department.
    for in_a_batch in [false, true] {
        let mut u = unit(&owner, &format!("heads-own-date-{in_a_batch}")).await;
        let yesterday = u.today.previous_day().unwrap();
        u.started(d(2022, 3, 2)).await;
        let a = u.hired("a", d(2012, 1, 2)).await;
        let b = u.hired("b", d(2012, 1, 2)).await;
        let c = u.hired("c", d(2012, 1, 2)).await;
        if in_a_batch {
            u.set_head_on(Some(a), Some(dated)).await;
        } else {
            u.primary(HeadTargetKind::OrgUnit, u.unit, a, dated).await;
        }
        let second = u.set_head(Some(b)).await;
        let followed = |head: Uuid| vec![(a, dated, Some(yesterday)), (head, u.today, None)];
        assert_eq!(u.terms().await.0, followed(b));
        assert_eq!(u.chart_heads().await.0, Some(b));
        u.store
            .undo_org_setup_batch(&cmd(&u.actor), second, port())
            .await
            .unwrap();
        assert_eq!(u.terms().await.0, vec![(a, dated, None)], "undone");
        u.set_head(Some(b)).await;
        u.set_head(Some(c)).await;
        assert_eq!(u.terms().await.0, followed(c), "b was the mistake, not a");
        u.set_head(None).await;
        assert_eq!(u.terms().await.0, vec![(a, dated, Some(yesterday))]);
    }
}

/// A workplace's head is put back by naming them again, which is what undoing an import does.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_workplace_head_put_back_has_the_term_they_had(owner: PgPool) {
    let u = unit(&owner, "heads-put-back").await;
    let dated = d(2023, 1, 2);
    let a = u.hired("a", d(2012, 1, 2)).await;
    let b = u.hired("b", d(2012, 1, 2)).await;
    let kind = HeadTargetKind::Workplace;
    u.primary(kind, u.workplace, a, dated).await;
    for head in [b, a] {
        u.set_workplace_head(head).await;
    }
    assert_eq!(
        u.workplace_terms().await,
        (Some(dated), vec![(a, dated, None)])
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_workplace_head_entered_during_setup_took_office_with_the_later_start(owner: PgPool) {
    let u = unit(&owner, "heads-setup-place").await;
    let opens: Date = sqlx::query_scalar("SELECT entity_workplace_admits_from($1)")
        .bind(u.workplace)
        .fetch_one(&owner)
        .await
        .unwrap();
    let old = u.hired("old", d(2001, 1, 2)).await;
    let new = u.hired("new", d(2026, 5, 7)).await;
    for (head, on) in [(old, opens), (new, d(2026, 5, 7))] {
        u.set_workplace_head(head).await;
        assert_eq!(
            u.workplace_terms().await,
            (Some(on), vec![(head, on, None)])
        );
        assert_eq!(u.chart_heads().await.1, Some(head));
    }
}
