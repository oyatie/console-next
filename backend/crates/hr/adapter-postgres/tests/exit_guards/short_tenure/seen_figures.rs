// SPDX-License-Identifier: LicenseRef-Proprietary
//! What somebody else corrected in a settlement is neither overwritten nor filed by a page that
//! has not shown it.
use super::ordinary_day::hired_on;
use super::*;
use console_platform_test_support::overlap::overlap;

const THEIRS: i64 = 11_000_000;

/// The settlement of a person with two years of service, who has left, on two people's screens.
struct Screens {
    pool: PgPool,
    w: World,
    id: Uuid,
    case: Value,
}

impl Screens {
    async fn open(pool: PgPool) -> Self {
        let (w, case) = prepared(&pool, "2024-10-13", "2026-10-13").await;
        lifecycle_grant::grant(&pool, w.org, w.hr_two).await;
        for (who, name) in [(w.hr_one, "First"), (w.hr_two, "Second")] {
            sqlx::query("UPDATE users SET display_name = $2 WHERE id = $1")
                .bind(who)
                .bind(name)
                .execute(&pool)
                .await
                .unwrap();
        }
        w.hr.apply_due((time::OffsetDateTime::now_utc() + Duration::hours(9)).date())
            .await
            .unwrap();
        let id = case["id"].as_str().unwrap().parse().unwrap();
        Self { pool, w, id, case }
    }

    /// A press of `who`: the settlement afterwards with the status of its case, or the refusal.
    async fn press(&self, who: Uuid, body: Value) -> Result<(String, Value), (u16, &'static str)> {
        let body = serde_json::from_value(body).unwrap();
        self.w
            .hr
            .draft_exit_approval(self.w.hr(who), self.id, body)
            .await
            .map(|case| {
                let package = serde_json::to_value(case.settlement_package).unwrap();
                (case.status, package)
            })
            .map_err(|refused| (refused.status.as_u16(), refused.code))
    }

    /// The wages and the severance on record.
    async fn stands(&self) -> (Option<i64>, Option<i64>) {
        sqlx::query_as(
            "SELECT average_wage_total_won, severance_pay_won FROM employee_exit_settlement_packages \
              WHERE exit_case_id = $1",
        )
        .bind(self.id)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }
}

/// A save of a total of three months' wages, made from the settlement computed at `seen`.
fn save(total: i64, seen: &Value) -> Value {
    let mut wages = wage_input();
    wages["average_wage_total_won"] = json!(total);
    json!({"submit": false, "settlement_input": wages, "expected_generated_at": seen})
}

fn submit(seen: &Value) -> Value {
    json!({"submit": true, "expected_generated_at": seen})
}

/// Two people save at the same moment what each made from the same settlement: whoever comes
/// second is refused, and what the first one saved stays, with their name.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn of_two_saves_at_once_the_second_replaces_nothing(pool: PgPool) {
    let s = Screens::open(pool).await;
    let register = console_compliance_adapter_postgres::statutory::load_statutory_register(
        &mut s.pool.acquire().await.unwrap(),
    )
    .await
    .unwrap();
    let mut seen = s.case["settlement_package"]["generated_at"].clone();
    for (round, (first, second, name)) in [
        (s.w.hr_one, s.w.hr_two, "First"),
        (s.w.hr_two, s.w.hr_one, "Second"),
    ]
    .into_iter()
    .enumerate()
    {
        let mine = 9_200_000 + i64::try_from(round).unwrap();
        let mut held = s.pool.begin().await.unwrap();
        sqlx::query("SELECT 1 FROM employees WHERE id = $1 FOR UPDATE")
            .bind(s.w.in_a)
            .execute(held.as_mut())
            .await
            .unwrap();
        let both = overlap(
            &s.pool,
            held,
            s.press(first, save(mine, &seen)),
            s.press(second, save(THEIRS, &seen)),
        )
        .await;
        assert!(both.overlapped && !both.meanwhile, "both wait for the case");
        let (_, saved) = both.first.unwrap();
        assert_eq!(both.second, Err((409, "settlement_changed")));
        assert_eq!(s.stands().await.0, Some(mine));
        let case =
            s.w.hr
                .exit_case(s.w.hr(second), s.id, &register)
                .await
                .unwrap();
        let read = serde_json::to_value(&case.settlement_package).unwrap();
        assert_eq!(read["generated_at"], saved["generated_at"]);
        assert_eq!(read["generated_by"], json!(first));
        assert_eq!(read["generated_by_name"], name);
        // Whoever may not read the figures is not told who computed them.
        let member = Principal::new(
            console_kernel_core::UserId::from_uuid(second),
            OrgId::from_uuid(s.w.org),
            BTreeSet::from([Role::Member]),
            BranchScope::All,
        );
        let mut tx = s.pool.begin().await.unwrap();
        console_platform_db::support::arm(&mut tx, member.org_id)
            .await
            .unwrap();
        let shown = console_hr_adapter_postgres::exits::reader::shown(&mut tx, &member, vec![case])
            .await
            .unwrap();
        let withheld = serde_json::to_value(&shown[0].settlement_package).unwrap();
        drop(tx);
        assert_eq!(withheld["figures_withheld"], true);
        assert_eq!(
            (
                withheld.get("generated_by"),
                withheld.get("generated_by_name")
            ),
            (None, None)
        );
        seen = read["generated_at"].clone();
    }
}

/// Headquarters computes the figures again when it confirms: a page opened before that saves
/// nothing.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_page_opened_before_headquarters_confirmed_saves_nothing(pool: PgPool) {
    let w = live(&pool).await;
    hired_on(&pool, &w, "2024-10-13").await;
    let c = report(&w, w.in_a, Some("PERSONAL"), "2026-10-13")
        .await
        .unwrap();
    let before = confirm(&w, &c, json!({})).await.unwrap();
    let case = confirm(&w, &c, json!({"hq_confirmation": true}))
        .await
        .unwrap();
    assert_eq!(case["status"], "HQ_CONFIRMED");

    let id = c["id"].as_str().unwrap().parse().unwrap();
    let s = Screens { pool, w, id, case };
    let read = |c: &Value| c["settlement_package"]["generated_at"].clone();
    let old = s.press(s.w.hr_one, save(9_200_000, &read(&before))).await;
    assert_eq!(old, Err((409, "settlement_changed")));
    assert_eq!(s.stands().await, (None, None));
    let now = save(9_200_000, &read(&s.case));
    let (status, _) = s.press(s.w.hr_one, now).await.unwrap();
    assert_eq!(status, "APPROVAL_DRAFTED");
}

/// What is filed is what the filer read: not a colleague's correction, and not figures the filing
/// itself would have to compute.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_submit_from_an_old_page_files_nothing(pool: PgPool) {
    let s = Screens::open(pool).await;
    let (one, two) = (s.w.hr_one, s.w.hr_two);
    let unread = s.case["settlement_package"]["generated_at"].clone();
    hired_on(&s.pool, &s.w, "2026-10-01").await;
    let refused = s.press(one, submit(&unread)).await;
    assert_eq!(
        refused,
        Err((409, "settlement_changed")),
        "a few days of service"
    );
    hired_on(&s.pool, &s.w, "2024-10-13").await;

    let (_, old) = s.press(one, save(9_200_000, &unread)).await.unwrap();
    let theirs = save(THEIRS, &old["generated_at"]);
    let (status, new) = s.press(two, theirs).await.unwrap();
    assert_eq!(status, "APPROVAL_DRAFTED");
    let refused = s.press(one, submit(&old["generated_at"])).await;
    assert_eq!(refused, Err((409, "settlement_changed")));
    let (status, filed) = s.press(one, submit(&new["generated_at"])).await.unwrap();
    assert_eq!(status, "SUBMITTED");
    assert_eq!(filed["severance_pay_won"], new["severance_pay_won"]);
    assert_eq!(
        s.stands().await,
        (Some(THEIRS), new["severance_pay_won"].as_i64())
    );
}

/// A page opened before this release names no settlement: it saves and files as it did.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_page_from_the_release_before_saves_and_files(pool: PgPool) {
    let s = Screens::open(pool).await;
    for total in [9_200_000, THEIRS] {
        let mut old = save(total, &Value::Null);
        old.as_object_mut().unwrap().remove("expected_generated_at");
        s.press(s.w.hr_one, old).await.unwrap();
        assert_eq!(s.stands().await.0, Some(total));
    }
    let (status, _) = s.press(s.w.hr_one, json!({"submit": true})).await.unwrap();
    assert_eq!(status, "SUBMITTED");
}
