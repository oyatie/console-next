//! `console-platform-db` — Postgres schema migrations and the `with_audit`
//! transactional helper.
//!
//! # Layering
//! This crate sits in the `platform` layer and is allowed to depend on
//! `console-kernel-core` (pure types) and `sqlx`. Domain and application crates
//! depend on this crate for the `with_audit` building block.
//!
//! # Append-only invariant
//! `audit_events` is structurally append-only: migration 0003 REVOKEs
//! UPDATE/DELETE from PUBLIC and installs BEFORE triggers that raise an
//! exception on any such attempt, even from privileged roles.
//!
//! # Offline query cache
//! Compile-time `query!` macros require either a live DATABASE_URL or a
//! committed `.sqlx/` offline cache. After schema changes run:
//!
//! ```sh
//! DATABASE_URL=postgres://localhost/console_dev \
//!     cargo sqlx prepare --workspace
//! ```
//!
//! then commit the regenerated `.sqlx/` directory. CI must set
//! `SQLX_OFFLINE=true`; missing cache entries fail the build explicitly.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod locking_snapshot;
pub use locking_snapshot::with_org_locking_snapshot;

mod act_day;
pub mod approval_heads;
mod audit_batch_tx;
mod audit_snapshot;
pub mod audit_tx;
mod audit_write;
pub mod code_issuance;
pub mod command_context;
pub mod command_outcomes;
pub mod durability;
pub mod error;
pub mod governance_finding;
pub mod idempotency;
pub mod inbox;
pub mod lifecycle;
pub mod period_lock;
pub mod request_fingerprint;
pub mod settings_read;
pub mod statutory_read;
pub mod support;
pub mod tenant_keys;
mod tenant_keys_rotation;
mod tenant_keys_sql;
pub mod versioning;
mod wage_unit;

pub use audit_snapshot::store_default_settings;
pub use audit_tx::{
    SubjectAuthzFreshness, insert_audit_event, read_subject_authz_freshness, with_audit,
    with_audited_snapshot, with_audits, with_org_conn, with_org_rollback, with_org_snapshot,
    with_phase_audits,
};
pub use code_issuance::issue_code;
pub use error::{DbError, watch_busy, watch_pool_timeouts};
pub use governance_finding::{
    OpenFinding, integrity_module_enabled_in_tx, run_best_effort_finding_tx, upsert_open_finding_tx,
};
pub use period_lock::{
    AttendanceQueue, DayLock, PERIOD_LOCKED, PeriodLockDomain, assert_employee_payroll_period_open,
    assert_period_open, assert_period_open_range, await_period_lock_key, lock_close_key,
    lock_period_lock_key, locked_period, mark_person_busy, mark_recording_busy,
    payroll_locks_by_day, period_lock_overlaps, queue_attendance_change,
};
pub use versioning::{ObjectVersionRecord, ObjectVersions};
