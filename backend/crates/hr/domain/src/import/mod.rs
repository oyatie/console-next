//! Employee import: header detection, PII classification, masking.

// --- lane: R2-import (moved from app/src/hr.rs) ---
pub mod classification;
pub mod company_review;
pub mod fields;
pub mod fields_org;
pub mod file_place;
pub mod pii;
pub mod rollback;
pub mod rrn;

// --- lane: IMPORT (BW-10) ---
pub mod cells;
pub mod plan;
pub mod plan_cells_id;
mod plan_dates;
mod plan_employer;
mod plan_first_place;
pub mod plan_people;
mod plan_place;
pub mod plan_rows;
mod plan_same_place;
pub mod setup_org;
pub mod workbook;

// --- lane: IMPORT-2 ---
pub mod detect;
mod detect_candidates;
pub mod detect_values;
pub mod exit_day;
pub mod facts;
pub mod form;
pub mod grid;
pub mod normalize;
pub mod numbering;
mod plan_identity;
mod plan_numbers;
pub mod plan_own;
mod plan_status;
pub mod review;
mod review_note;
mod review_said;
mod review_values;
pub mod rrn_value;

// --- lane: BE-MIG (walkthrough W02/W03/W05/W12) ---
pub mod names;
pub mod plan_group;
pub mod roster_cells;
pub mod samples;
pub mod summary;
pub mod tier;
pub mod unit_path;

// --- lane: UX-R3 IMPORT ---
pub mod sex;

#[cfg(test)]
mod detect_restricted_tests;
