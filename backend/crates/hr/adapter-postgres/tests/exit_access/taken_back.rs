// SPDX-License-Identifier: LicenseRef-Proprietary
//! An exit taken back gives the access back that it ended.
use super::after_the_last_day::{ACTIVE, SESSIONS};
use super::jobs_and_owners::HOLDS;
use super::*;
use console_hr_adapter_postgres::exits::types::CloseEmployeeExitCaseRequest;
use console_platform_authz::access::only_hands_over_tx;
use console_platform_authz::{EffectiveFeatureGrant, Feature, PermissionLevel};

pub(crate) const ENDS: &str = "SELECT array_agg(COALESCE(valid_to, 'infinity')::text ORDER BY id) FROM access_grants WHERE account_id = $1";
const GIVEN_BACK: &str = "SELECT count(*) FROM audit_events WHERE target_id = $1::text AND \
     action IN ('user.access.give_back', 'user.activate') AND after_snap ->> 'reason' = 'exit_taken_back'";

impl World {
    async fn exit_case(&self, employee: Uuid) -> Uuid {
        self.scalar(
            "SELECT id FROM employee_exit_cases WHERE employee_id = $1 ORDER BY created_at DESC LIMIT 1",
            employee,
        )
        .await
    }

    /// What the page of the case tells whoever is about to take it back.
    async fn says_ownership_ended(&self, employee: Uuid) -> bool {
        self.tells(&self.ops, employee).await
    }

    async fn tells(&self, reader: &Principal, employee: Uuid) -> bool {
        let case = self.exit_case(employee).await;
        let register = console_compliance_adapter_postgres::statutory::load_statutory_register(
            &mut self.owner.acquire().await.unwrap(),
        )
        .await
        .unwrap();
        let read = self.hr.exit_case(reader.clone(), case, &register).await;
        read.unwrap().ops_holding_ended
    }

    /// Reads the directory, and holds `more`.
    fn reader(&self, more: &[Feature]) -> Principal {
        let held = [&[Feature::EmployeeDirectoryRead], more].concat();
        let grants = held.into_iter().map(|feature| {
            EffectiveFeatureGrant::new(feature, PermissionLevel::Allow, BranchScope::All)
        });
        Principal::new(
            self.ops.user_id,
            self.ops.org_id,
            BTreeSet::new(),
            BranchScope::All,
        )
        .with_effective_feature_grants(grants.collect())
    }

    pub(crate) async fn take_back(&self, employee: Uuid) {
        let case = self.exit_case(employee).await;
        let body: CloseEmployeeExitCaseRequest =
            serde_json::from_value(json!({ "reason": "stays after all" })).unwrap();
        self.hr
            .close_exit_case(self.ops.clone(), case, body, "REJECTED")
            .await
            .unwrap();
    }

    async fn hands_over_only(&self, account: Uuid, day: Date) -> bool {
        let mut tx = self.owner.begin().await.unwrap();
        only_hands_over_tx(&mut tx, self.org, account, day)
            .await
            .unwrap()
    }

    /// Writes what the guards let nobody write, such as a role that starts later than it was given.
    pub(crate) async fn set_up(&self, sql: &'static str, account: Uuid) {
        let mut tx = self.owner.begin().await.unwrap();
        sqlx::query("SET LOCAL session_replication_role = replica")
            .execute(tx.as_mut())
            .await
            .unwrap();
        sqlx::query(sql)
            .bind(account)
            .execute(tx.as_mut())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn run(&self, sql: &'static str, account: Uuid) {
        sqlx::query(sql)
            .bind(account)
            .execute(&self.owner)
            .await
            .unwrap();
    }
}

/// Before the last day nothing has ended yet, and nothing ends any more.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_planned_exit_taken_back_ends_no_role(pool: PgPool) {
    let w = world(pool).await;
    let (employee, account) = w.hr_worker().await;
    w.run(
        "UPDATE access_grants SET valid_to = NULL WHERE id = (SELECT min(id::text)::uuid FROM access_grants WHERE account_id = $1)",
        account,
    )
    .await;
    let before: Vec<String> = w.scalar(ENDS, account).await;
    w.exit(employee, kst_today().next_day().unwrap())
        .await
        .unwrap();
    assert_ne!(w.scalar::<Vec<String>>(ENDS, account).await, before);

    w.take_back(employee).await;
    assert_eq!(w.scalar::<Vec<String>>(ENDS, account).await, before);
    assert!(w.scalar::<bool>(ACTIVE, account).await);
    assert_eq!(w.scalar::<i64>(SESSIONS, account).await, 1, "still at work");
    assert_eq!(w.scalar::<i64>(GIVEN_BACK, account).await, 1);
}

/// After the closing the login opens again without a session or a passkey, whether HR's confirmation closed it or the
/// daily run; a role that had not begun comes back too.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_closed_login_opens_again_with_its_roles(pool: PgPool) {
    let w = world(pool).await;
    let today = kst_today();
    for last_day in [today.previous_day().unwrap(), today] {
        let (employee, account) = w.hr_worker().await;
        w.set_up(
            "UPDATE access_grants SET valid_from = now() + interval '3 days' \
              WHERE id = (SELECT min(id::text)::uuid FROM access_grants WHERE account_id = $1)",
            account,
        )
        .await;
        let before: Vec<String> = w.scalar(ENDS, account).await;
        w.exit(employee, last_day).await.unwrap();
        w.hr.apply_due(today.next_day().unwrap()).await.unwrap();
        assert!(!w.scalar::<bool>(ACTIVE, account).await);

        w.take_back(employee).await;
        assert!(w.scalar::<bool>(ACTIVE, account).await);
        assert_eq!(w.scalar::<Vec<String>>(ENDS, account).await, before);
        assert_eq!(w.scalar::<i64>(SESSIONS, account).await, 0, "signs in anew");
        assert_eq!(w.scalar::<i64>(GIVEN_BACK, account).await, 2);
    }
}

/// The exit of the second job closed the login that hangs on the first; taken back, it opens again.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_second_job_taken_back_opens_the_login_of_the_first(pool: PgPool) {
    let w = world(pool).await;
    let (first, account) = w.hr_worker().await;
    let second = w.second_job(first).await;
    let yesterday = kst_today().previous_day().unwrap();
    let before: Vec<String> = w.scalar(ENDS, account).await;
    for job in [first, second] {
        w.exit(job, yesterday).await.unwrap();
    }
    assert!(!w.scalar::<bool>(ACTIVE, account).await);

    w.take_back(second).await;
    assert!(w.scalar::<bool>(ACTIVE, account).await);
    assert_eq!(w.scalar::<Vec<String>>(ENDS, account).await, before);
}

/// What somebody else ended or gave since is theirs: a revoked role, one given anew, a login blocked again.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn what_somebody_else_decided_since_stays(pool: PgPool) {
    let w = world(pool).await;
    let (employee, account) = w.hr_worker().await;
    w.exit(employee, kst_today().previous_day().unwrap())
        .await
        .unwrap();
    // One role is taken away for good and the other given anew; the login was opened and blocked again.
    w.run(
        "UPDATE access_grants SET status = 'REVOKED', revoked_at = now(), revoked_by = granted_by \
          WHERE id = (SELECT min(id::text)::uuid FROM access_grants WHERE account_id = $1)",
        account,
    )
    .await;
    w.run(
        "INSERT INTO access_grants (org_id, account_id, role_id, scope_kind, valid_from, valid_to, change_mode, reason_code, granted_by) \
         SELECT org_id, account_id, role_id, scope_kind, now() + interval '1 hour', now() + interval '1 month', change_mode, reason_code, granted_by \
           FROM access_grants WHERE account_id = $1 AND status = 'ACTIVE'",
        account,
    )
    .await;
    w.run(
        "INSERT INTO audit_events (id, org_id, actor, action, target_type, target_id, trace_id, span_id, occurred_at) \
         SELECT gen_random_uuid(), org_id, NULL, 'user.deactivate', 'user', id::text, repeat('a', 32), repeat('b', 16), \
                now() + interval '1 minute' FROM users WHERE id = $1",
        account,
    )
    .await;
    let before: Vec<String> = w.scalar(ENDS, account).await;

    w.take_back(employee).await;
    assert_eq!(w.scalar::<Vec<String>>(ENDS, account).await, before);
    assert!(
        !w.scalar::<bool>(ACTIVE, account).await,
        "blocked by somebody"
    );
    assert_eq!(w.scalar::<i64>(GIVEN_BACK, account).await, 0);
}

const OWNS: &str =
    "UPDATE users SET is_tenant_ops = true, roles = ARRAY['SUPER_ADMIN'] WHERE id = $1";

/// regression: an owner who came back beside a second owner had lost the ops account, and nobody was told.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_owner_comes_back_without_the_ownership_and_the_case_says_so(pool: PgPool) {
    let w = world(pool).await;
    let yesterday = kst_today().previous_day().unwrap();
    let (employee, account) = w.hr_worker().await;
    let (colleague, _) = w.hr_worker().await;
    w.run(OWNS, account).await;
    let before: Vec<String> = w.scalar(ENDS, account).await;
    for leaver in [employee, colleague] {
        w.exit(leaver, yesterday).await.unwrap();
    }
    assert!(w.says_ownership_ended(employee).await);
    assert!(!w.says_ownership_ended(colleague).await, "held nothing");
    // Either tier may reject the case; whoever only reads it is told the person, the last day and the stage.
    for tier in [Feature::ExitCaseHrConfirm, Feature::ExitCaseHqConfirm] {
        assert!(w.tells(&w.reader(&[tier]), employee).await);
    }
    assert!(!w.tells(&w.reader(&[]), employee).await);

    w.take_back(employee).await;
    assert!(w.scalar::<bool>(ACTIVE, account).await);
    assert_eq!(w.scalar::<Vec<String>>(ENDS, account).await, before);
    assert!(
        !w.scalar::<bool>(HOLDS, account).await,
        "another holder names them"
    );
    assert!(w.says_ownership_ended(employee).await);
    w.run(OWNS, account).await;
    assert!(!w.says_ownership_ended(employee).await, "named again");
}

/// The only owner kept the ops account to hand it over; taken back, it opens everything again.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_only_owner_has_everything_again(pool: PgPool) {
    let w = world(pool).await;
    let (employee, account) = w.hr_worker().await;
    let before: Vec<String> = w.scalar(ENDS, account).await;
    let last_day = kst_today().next_day().unwrap();
    let after = last_day.next_day().unwrap();
    w.exit(employee, last_day).await.unwrap();
    w.run(OWNS, account).await;
    w.ops_holds(false).await;
    w.hr.apply_due(after).await.unwrap();
    assert!(w.hands_over_only(account, after).await);
    assert!(!w.says_ownership_ended(employee).await, "still theirs");

    w.take_back(employee).await;
    assert!(!w.hands_over_only(account, after).await);
    assert!(w.scalar::<bool>(ACTIVE, account).await && w.scalar::<bool>(HOLDS, account).await);
    assert_eq!(w.scalar::<Vec<String>>(ENDS, account).await, before);
}
