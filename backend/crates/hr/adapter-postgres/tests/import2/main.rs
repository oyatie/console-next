#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! IMPORT-2 (decisions #25, #26) on a `console_rt` pool: the sealed
//! resident registration number and its tombstone, any-layout import, the
//! needs-review queue, mapping memory, employee number change and
//! renumbering.

mod apply_authorization;
mod apply_progress;
mod apply_timeout;
mod atomic_apply;
mod catalogue;
mod company_names;
mod crews;
mod crews_beside;
mod crews_grant;
mod crews_rollback;
#[path = "../../../../entity/adapter-postgres/tests/common/mod.rs"]
mod entity_fixture;
mod exit_column_answers;
mod exit_repair;
mod field_reveal;
mod file_place;
mod file_place_entity;
mod file_place_hold;
mod first_place;
#[path = "../emp_create/fixture.rs"]
mod fixture;
mod flow;
mod form_entities;
mod form_lists;
mod harness;
mod identity;
mod left_out;
#[path = "../support/lifecycle_grant.rs"]
mod lifecycle_grant;
mod memory;
mod memory_company;
mod mig_job;
mod mig_reconcile;
mod mig_roster;
mod mig_unplaced;
mod mig_values;
mod number;
mod off_columns;
mod opening_setup;
mod phone_untyped;
mod phone_untyped_card;
mod place_scope;
mod prehire_cells_and_id;
mod prehire_nbsp_uniqueness;
mod prehire_step_up_rollback;
mod profile_beside_import;
mod r3_answers;
mod r3_cap;
mod r3_facts;
mod r3_import;
mod r3_opening;
mod reconcile;
mod reconcile_unplaced;
mod restricted_remap;
mod rollback;
mod rollback_burst;
mod roster_emergency;
mod roster_facts;
mod roster_identity;
mod roster_label_block;
mod roster_staged_ttl;
mod rrn_audit;
mod rrn_governed;
mod rrn_plaintext;
mod rrn_read;
mod rrn_tombstone;
mod second_upload;
mod second_upload_changes;
mod second_upload_places;
mod second_upload_undo;
mod second_upload_undo_place;
mod second_upload_undo_taken_back;
mod settle_beside_hr;
mod settle_statements;
mod setup_holds;
mod setup_org;
mod setup_org_guards;
mod setup_org_stays;
mod setup_org_values;
mod setup_removal;
mod setup_removal_entity_move;
mod setup_removal_holds;
mod setup_removal_merge;
mod setup_removal_races;
mod setup_removal_rollback;
mod setup_start_over;
mod setup_start_over_counts;
mod setup_start_over_failed;
mod setup_start_over_forget;
mod setup_start_over_history;
mod setup_start_over_merged;
mod setup_start_over_operator;
#[allow(dead_code)]
#[path = "../import_home_branch/shared.rs"]
mod shared;
mod sole_entity;
mod statistics;
mod step_up_arc_fix;
mod unit_path;
mod untyped_profile;
