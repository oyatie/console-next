//! Employee import (moved from `app/src/hr.rs`, R2-import). The calamine
//! workbook readers and the multipart upload stay in `app` until Tier 1 step 4.

pub mod apply;
pub mod apply_drive;
pub(crate) mod apply_drive_helpers;
pub mod apply_job;
mod apply_progress;
pub mod apply_resume;
pub mod apply_rows;
pub mod canonical;
pub mod dry_run;
pub mod effects;
mod exit_question;
pub mod fact_catalogs;
pub mod header;
pub mod identity;
pub mod mask;
pub mod parsed;
pub mod period;
pub mod persist;
pub mod plan_facts;
pub(crate) mod plan_staged;
pub mod preview;
pub mod rollback;
mod rollback_facts;
pub mod run_record;
pub mod settle;
pub mod settle_facts;
mod settle_hires;
mod settle_profile;
pub mod staged_facts;
mod staged_ttl;
mod statistics;
pub mod store;
pub mod types;

// --- lane: IMPORT-2 ---
pub mod caps;
pub mod form_book;
pub mod identities;
mod identities_form;
mod identities_record;
pub mod memory;
mod nameless;
mod own_lines;
pub mod phones;
pub mod plan_run;
pub mod review;
mod review_place;
mod rollback_dependencies;
pub mod settle_setup;
mod setup_create;
mod setup_removals;
pub mod sheet;
mod sheet_canonical;
mod sheet_company;
mod sheet_identity;
mod sheet_place;
pub mod workbook;

// --- lane: BE-EMP-UI ---
pub mod crews;
pub mod reconcile;
mod reconcile_company;
pub mod reconcile_rows;
pub mod reconcile_write;

// --- lane: BE-MIG (E8) ---
pub mod unit_paths;
pub mod unplaced;

// --- lane: UX-R3 IMPORT ---
pub mod apply_report;
pub mod cells_repair;
pub mod company;
pub mod row_identifier;
mod row_identifier_stage;

#[cfg(test)]
mod sheet_restricted_tests;
