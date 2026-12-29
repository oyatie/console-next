// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Leave requests in the approval inbox: who meets one, what they are shown, and what each
//! decision writes or refuses.
#[path = "leave_approvals_api/alone.rs"]
mod alone;
#[path = "leave_approvals_api/alone_accounts.rs"]
mod alone_accounts;
#[path = "leave_approvals_api/busy.rs"]
mod busy;
#[path = "leave_approvals_api/charge.rs"]
mod charge;
#[path = "leave_approvals_api/closing.rs"]
mod closing;
#[path = "leave_approvals_api/decisions.rs"]
mod decisions;
#[path = "leave_approvals_api/filing.rs"]
mod filing;
#[path = "leave_approvals_api/inbox.rs"]
mod inbox;
#[path = "leave_approvals_api/moved.rs"]
mod moved;
#[path = "leave_approvals_api/other_days.rs"]
mod other_days;
#[path = "leave_approvals_api/other_days_race.rs"]
mod other_days_race;
#[path = "leave_approvals_api/other_days_refused.rs"]
mod other_days_refused;
#[path = "leave_approvals_api/own.rs"]
mod own;
#[path = "leave_approvals_api/own_to_dos.rs"]
mod own_to_dos;
#[path = "../../test-support/person_fixtures.rs"]
mod people;
#[path = "leave_approvals_api/persons.rs"]
mod persons;
#[path = "leave_approvals_api/readers.rs"]
mod readers;
#[allow(dead_code)] // The leave page tests use the rest of the seed.
#[path = "support/leave_self_service_seed.rs"]
mod seed;
#[path = "support/bank_step_up.rs"]
mod step_up;
#[path = "support/self_service_harness.rs"]
mod support;
#[path = "leave_approvals_api/told.rs"]
mod told;
#[path = "leave_approvals_api/unapprovable.rs"]
mod unapprovable;
#[path = "leave_approvals_api/world.rs"]
mod world;
