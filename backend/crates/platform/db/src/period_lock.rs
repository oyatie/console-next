//! Period locks (freeze windows) — the enforcement half of month-close.
//!
//! An effective `period_locks` row (`period_lock_effective()`, migration 0248:
//! never unlocked, or its unlock window has expired) freezes writes whose
//! business date falls inside `[period_start, period_end]` for one domain
//! (`payroll` or `accounting`). Every mutation that stamps a date must call
//! [`assert_period_open`] (single date) or [`assert_period_open_range`]
//! (period-shaped writes) inside its already-armed transaction; the check is
//! RLS-scoped, so it only ever sees the caller's own tenant locks.
//!
//! The guard fails closed with `KernelError::conflict` coded
//! [`PERIOD_LOCKED`] (HTTP 409 through every domain error mapper), naming the
//! lock, who locked it, the domain and the locked window (BW-15), so the
//! caller can render an actionable "period closed" error.

use console_kernel_core::KernelError;
use sqlx::postgres::PgRow;
use sqlx::{Acquire, Postgres, Row, Transaction};
use time::format_description::well_known::Rfc3339;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::error::{DbError, mark_busy};

mod request;
mod unlock;

pub use request::{
    NewUnlockRequest, UnlockRequest, UnlockRequestRecord, approve_unlock_request_in_tx,
    latest_unlock_requests_in_tx, load_open_unlock_request_for_update, open_unlock_request_in_tx,
    reject_unlock_request_in_tx,
};
pub use unlock::{
    LockRow, UnlockWrite, append_successor_in_tx, load_lock_for_update, relock_expired_in_tx,
    unlock_in_tx,
};

/// The error code of every lock refusal (BW-15; OD-8: new wording, new code).
pub const PERIOD_LOCKED: &str = "period_locked";

/// Business domains a period lock can freeze. Matches the `period_locks.domain`
/// CHECK constraint (migration 0107).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeriodLockDomain {
    Payroll,
    Accounting,
}

impl PeriodLockDomain {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Payroll => "payroll",
            Self::Accounting => "accounting",
        }
    }

    /// Parse a client-supplied domain string, fail-closed on anything unknown.
    pub fn parse(value: &str) -> Result<Self, KernelError> {
        match value {
            "payroll" => Ok(Self::Payroll),
            "accounting" => Ok(Self::Accounting),
            other => Err(KernelError::validation(format!(
                "unknown period lock domain '{other}' (expected payroll|accounting)"
            ))),
        }
    }
}

impl std::fmt::Display for PeriodLockDomain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Refuse the mutation when `date` falls inside an active lock for `domain`.
///
/// Runs inside the caller's armed transaction (`with_audit`/`with_audits`/
/// `with_org_conn`), so RLS confines the lookup to the current tenant and the
/// refusal rolls the whole mutation back.
pub async fn assert_period_open(
    tx: &mut Transaction<'_, Postgres>,
    domain: PeriodLockDomain,
    date: Date,
) -> Result<(), KernelError> {
    assert_period_open_range(tx, domain, date, date).await
}

/// Refuse the mutation when `[start, end]` overlaps an active lock for `domain`.
pub async fn assert_period_open_range(
    tx: &mut Transaction<'_, Postgres>,
    domain: PeriodLockDomain,
    start: Date,
    end: Date,
) -> Result<(), KernelError> {
    check_open(tx, domain, start, end, &[]).await
}

/// Freeze clock events for a member of the locked group on the event's business date.
/// The shared advisory lock lets other employees clock in while ordering against group or freeze changes.
pub async fn assert_employee_payroll_period_open(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    date: Date,
) -> Result<(), KernelError> {
    let domain = PeriodLockDomain::Payroll;
    share_period_lock_key(tx, domain, org)
        .await
        .map_err(sqlx_internal)?;
    let groups: Vec<Uuid> = sqlx::query_scalar("SELECT employee_pay_groups_on($1, $2, $3)")
        .bind(org)
        .bind(employee)
        .bind(date)
        .fetch_all(tx.as_mut())
        .await
        .map_err(sqlx_internal)?;
    check_open(tx, domain, date, date, &groups).await
}

/// The locked period of `domain` that holds `date`: its lock, first and last day. For a refusal that
/// names the period once instead of repeating the sentence of [`assert_period_open`].
pub async fn locked_period(
    tx: &mut Transaction<'_, Postgres>,
    domain: PeriodLockDomain,
    date: Date,
) -> Result<Option<(Uuid, Date, Date)>, sqlx::Error> {
    lock_over(tx, domain, date, date, &[])
        .await?
        .map(|lock| {
            Ok((
                lock.try_get("id")?,
                lock.try_get("period_start")?,
                lock.try_get("period_end")?,
            ))
        })
        .transpose()
}

async fn lock_over(
    tx: &mut Transaction<'_, Postgres>,
    domain: PeriodLockDomain,
    start: Date,
    end: Date,
    groups: &[Uuid],
) -> Result<Option<PgRow>, sqlx::Error> {
    sqlx::query(
        "SELECT id, locked_by, locked_at, period_start, period_end FROM period_locks \
         WHERE domain = $1 AND (pay_group_id IS NULL OR pay_group_id = ANY($4)) AND period_lock_effective(period_locks) \
           AND period_start <= $3 AND period_end >= $2 \
         ORDER BY locked_at DESC LIMIT 1",
    )
    .bind(domain.as_str())
    .bind(start)
    .bind(end)
    .bind(groups)
    .fetch_optional(tx.as_mut())
    .await
}

async fn check_open(
    tx: &mut Transaction<'_, Postgres>,
    domain: PeriodLockDomain,
    start: Date,
    end: Date,
    groups: &[Uuid],
) -> Result<(), KernelError> {
    let lock = lock_over(tx, domain, start, end, groups)
        .await
        .map_err(|e| kernel_internal(DbError::Sqlx(e)))?;

    if let Some(row) = lock {
        let lock_id: Uuid = row.try_get("id").map_err(sqlx_internal)?;
        let locked_by: Option<Uuid> = row.try_get("locked_by").map_err(sqlx_internal)?;
        let locked_at: OffsetDateTime = row.try_get("locked_at").map_err(sqlx_internal)?;
        let period_start: Date = row.try_get("period_start").map_err(sqlx_internal)?;
        let period_end: Date = row.try_get("period_end").map_err(sqlx_internal)?;
        let locked_by = locked_by.map_or_else(|| "the system".to_owned(), |id| id.to_string());
        let locked_at = locked_at
            .format(&Rfc3339)
            .map_err(|e| KernelError::internal(format!("period lock check failed: {e}")))?;
        // The lock identity (id, who, when) goes before " period ": the frozen
        // Korean fallback (request-context error_i18n) matches from the first
        // " period " on, and none of these three can contain it.
        return Err(KernelError::conflict(format!(
            "lock {lock_id} by {locked_by} at {locked_at}: {domain} period {period_start}..{period_end} is locked; write dated {start}..{end} refused"
        ))
        .with_code(PERIOD_LOCKED));
    }
    Ok(())
}

/// A payroll lock over one day of an employee.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DayLock {
    pub employee: Uuid,
    pub day: Date,
    pub lock: Uuid,
    pub locked_at: OffsetDateTime,
    pub in_force: bool,
}

/// For the days `(employee, day, before)` that a payroll lock made before `before` covers, of the
/// company or of the pay group the employee was in then: one such lock each, one in force first and
/// then the company's.
///
/// A look-up, not a gate: it takes no period key, so a lock made at the same moment may not show.
pub async fn payroll_locks_by_day(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    days: &[(Uuid, Date, OffsetDateTime)],
) -> Result<Vec<DayLock>, sqlx::Error> {
    let rows: Vec<(Uuid, Date, Uuid, OffsetDateTime, bool)> = sqlx::query_as(
        "SELECT DISTINCT ON (d.employee_id, d.day) d.employee_id, d.day, l.id, l.locked_at, period_lock_effective(l) \
         FROM unnest($2::uuid[], $3::date[], $4::timestamptz[]) d(employee_id, day, before) \
         JOIN period_locks l ON l.org_id = $1 AND l.domain = 'payroll' \
           AND d.day BETWEEN l.period_start AND l.period_end AND l.locked_at < d.before \
         WHERE l.pay_group_id IS NULL OR l.pay_group_id IN (SELECT employee_pay_groups_on($1, d.employee_id, d.day)) \
         ORDER BY d.employee_id, d.day, period_lock_effective(l) DESC, l.pay_group_id IS NULL DESC, l.locked_at DESC",
    )
    .bind(org)
    .bind(days.iter().map(|d| d.0).collect::<Vec<_>>())
    .bind(days.iter().map(|d| d.1).collect::<Vec<_>>())
    .bind(days.iter().map(|d| d.2).collect::<Vec<_>>())
    .fetch_all(tx.as_mut())
    .await?;
    let lock = |(employee, day, lock, locked_at, in_force)| DayLock {
        employee,
        day,
        lock,
        locked_at,
        in_force,
    };
    Ok(rows.into_iter().map(lock).collect())
}

/// Whether an effective lock already covers a day of `start..=end`. One over the same days is
/// refused then: of everyone beside any lock, of a pay group beside everyone's or its own.
/// Whoever is told to lock a period is told by this same question.
pub async fn period_lock_overlaps(
    tx: &mut Transaction<'_, Postgres>,
    domain: PeriodLockDomain,
    pay_group: Option<Uuid>,
    start: Date,
    end: Date,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM period_locks \
         WHERE domain = $1 AND period_lock_effective(period_locks) \
           AND (pay_group_id IS NULL OR $4::uuid IS NULL OR pay_group_id = $4) \
           AND period_start <= $3 AND period_end >= $2)",
    )
    .bind(domain.as_str())
    .bind(start)
    .bind(end)
    .bind(pay_group)
    .fetch_one(tx.as_mut())
    .await
}

/// Serialize a period-lock CREATE with every gated write that re-checks the
/// freeze window, by taking one per-tenant, per-domain advisory lock on BOTH
/// sides of the race.
///
/// A gated write folds its freeze-window check into the write statement, which
/// closes the gap where a lock commits between a phase-1 read and the write's
/// snapshot. It does NOT close the smaller gap where a lock commits after the
/// write statement's snapshot but before the write commits: under READ
/// COMMITTED the two inserts touch unrelated rows and both can commit. The gated
/// writer must therefore take this key before it reads the locks, and the lock
/// creator at the latest before it commits, so
/// the two are ordered strictly before-or-after each other and the writer either
/// sees the committed lock (refused) or commits before the lock exists (a draft
/// that predates the freeze). Transaction-scoped: released on commit/rollback.
///
/// Returns the raw driver error so both callers (`StageDraftError::Db`,
/// `AttendanceStoreError::Sql`) can convert it with their existing `From` impls.
///
/// The order of the locks around a payroll period, the same for every request: attendance months, the
/// earliest first; the key of a close; this key. A change waits for a close at the close's own key: in
/// line for this one, it would hold up every clock-in that comes after it.
pub async fn lock_period_lock_key(
    tx: &mut Transaction<'_, Postgres>,
    domain: PeriodLockDomain,
    org_id: Uuid,
) -> Result<(), sqlx::Error> {
    if domain == PeriodLockDomain::Payroll {
        lock_key("pg_advisory_xact_lock_shared", tx, close_key(org_id)).await?;
    }
    lock_key("pg_advisory_xact_lock", tx, period_lock_key(domain, org_id)).await
}

/// Lets one close of the company at a time judge its month, and none of the changes that take
/// [`lock_period_lock_key`] meanwhile. Clock-ins go on: what is judged and stored has none of their times.
pub async fn lock_close_key(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
) -> Result<(), sqlx::Error> {
    lock_key("pg_advisory_xact_lock", tx, close_key(org_id)).await
}

async fn lock_key(
    lock: &'static str,
    tx: &mut Transaction<'_, Postgres>,
    key: String,
) -> Result<(), sqlx::Error> {
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT {lock}(hashtextextended($1, 0))"
    )))
    .bind(key)
    .execute(tx.as_mut())
    .await
    .map(drop)
    .inspect_err(|error| mark_busy(error, PERIOD_BUSY))
}

/// Waits until every write that has the key now, or asked for it before, has ended, and keeps
/// nothing: a savepoint holds the shared key and is rolled back. The caller may hold attendance
/// months, which a writer takes before the key and never after it.
pub async fn await_period_lock_key(
    tx: &mut Transaction<'_, Postgres>,
    domain: PeriodLockDomain,
    org_id: Uuid,
) -> Result<(), sqlx::Error> {
    let mut wait = tx.begin().await?;
    share_period_lock_key(&mut wait, domain, org_id).await?;
    wait.rollback().await
}

async fn share_period_lock_key(
    tx: &mut Transaction<'_, Postgres>,
    domain: PeriodLockDomain,
    org_id: Uuid,
) -> Result<(), sqlx::Error> {
    lock_key(
        "pg_advisory_xact_lock_shared",
        tx,
        period_lock_key(domain, org_id),
    )
    .await
}

/// A period of either domain, whoever has it: a lock, a close, an HR change.
const PERIOD_BUSY: &str = "period_busy";
/// An attendance month that a calculation, a close or another save works on.
const MONTH_BUSY: &str = "payroll_busy";

/// Names the wait for a person's row that ended with `error`: whoever has it for long closes their workplace
/// or changes their record, and works on a period like the others.
pub fn mark_person_busy(error: &sqlx::Error) {
    mark_busy(error, PERIOD_BUSY);
}

/// The changes of a company's attendance that go one at a time, each kind with the seed of its key.
#[derive(Clone, Copy)]
pub enum AttendanceQueue {
    Schedules = 7319,
    Records = 7320,
}

/// Waits for the change before this one. It may itself be waiting for a close or for a month, and whoever gives up
/// behind it has waited for the same.
pub async fn queue_attendance_change(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    queue: AttendanceQueue,
) -> Result<(), sqlx::Error> {
    let busy = match queue {
        AttendanceQueue::Schedules => PERIOD_BUSY,
        AttendanceQueue::Records => MONTH_BUSY,
    };
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text, $2))")
        .bind(org_id)
        .bind(queue as i64)
        .execute(tx.as_mut())
        .await
        .map(drop)
        .inspect_err(|error| mark_busy(error, busy))
}

fn close_key(org: Uuid) -> String {
    format!("console.attendance-close|{org}")
}

fn period_lock_key(domain: PeriodLockDomain, org: Uuid) -> String {
    format!("console.period-lock|{domain}|{org}")
}

fn kernel_internal(err: DbError) -> KernelError {
    KernelError::internal(format!("period lock check failed: {err}"))
}

fn sqlx_internal(err: sqlx::Error) -> KernelError {
    kernel_internal(DbError::Sqlx(err))
}

/// Order payroll evidence verification, attendance decisions and edits on the same local calendar month.
pub async fn lock_attendance_month(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org_id: uuid::Uuid,
    month: time::Date,
) -> Result<(), sqlx::Error> {
    let material = format!("attendance-close-v1|{}|{}", org_id, month);
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(material)
        .execute(tx.as_mut())
        .await
        .map(drop)
        .inspect_err(|error| mark_busy(error, MONTH_BUSY))
}
