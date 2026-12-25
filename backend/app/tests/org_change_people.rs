#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! UX-R2 ORGCHANGE over HTTP: an org change moves its people. Moving a department
//! to another workplace moves everyone placed in it (a dated relocation each), a
//! dissolution that moves members records each one's reassignment, a merge keeps its successor,
//! and a scheduled change can be cancelled, rescheduled, or applies on its
//! effective date by itself (regression: org-01, org-04, org-05, org-07, org-02).

#[path = "org_change_people/access_moves.rs"]
mod access_moves;
#[path = "org_change_people/access_moves_as_read.rs"]
mod access_moves_as_read;
#[path = "org_change_people/access_moves_at_once.rs"]
mod access_moves_at_once;
#[path = "org_change_people/access_moves_held_back.rs"]
mod access_moves_held_back;
#[path = "org_change_people/access_moves_many.rs"]
mod access_moves_many;
#[path = "org_change_people/access_moves_proposed.rs"]
mod access_moves_proposed;
#[path = "org_change_people/access_moves_who.rs"]
mod access_moves_who;
#[path = "org_change_people/dated.rs"]
mod dated;
#[path = "org_change_people/depth.rs"]
mod depth;
#[path = "org_change_people/dissolve.rs"]
mod dissolve;
#[path = "org_change_people/effects.rs"]
mod effects;
#[path = "org_change_people/ends.rs"]
mod ends;
#[path = "org_change_people/fixture.rs"]
mod fixture;
#[path = "org_change_people/follow.rs"]
mod follow;
#[path = "support/go_live.rs"]
mod go_live;
#[path = "emp_ui_routes/harness.rs"]
mod harness;
#[path = "org_change_people/held.rs"]
mod held;
#[path = "org_change_people/hired_today.rs"]
mod hired_today;
#[path = "org_change_people/impact_concurrency.rs"]
mod impact_concurrency;
#[path = "org_change_people/late.rs"]
mod late;
#[allow(dead_code)]
#[path = "../../test-support/org_change_fixtures.rs"]
mod org_change_fixtures;
#[path = "org_change_people/overlap.rs"]
mod overlap;
#[path = "../../test-support/person_fixtures.rs"]
mod person_fixtures;
#[path = "org_change_people/redate.rs"]
mod redate;
#[allow(dead_code)]
#[path = "support/reference_logs.rs"]
mod reference_logs;
#[path = "org_change_people/refusals.rs"]
mod refusals;
#[path = "org_change_people/schedule.rs"]
mod schedule;
