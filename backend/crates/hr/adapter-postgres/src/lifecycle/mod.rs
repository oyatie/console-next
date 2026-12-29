//! Lifecycle: the write core shared by the lifecycle and exit paths (moved
//! from `app/src/hr.rs` in R2-exits; R2-life moves the handlers).

pub mod prepare;
pub mod record;
mod record_write;
pub mod rows;
pub mod rules;
pub mod schedule_sql;
pub mod store;
pub mod types;

// --- lane: R2-life ---
pub(crate) mod action_refusals;
mod apply_due;
mod audit;
mod bulk;
mod cancel;
mod company_names;
mod events;
pub(crate) mod leaver_logins;
pub mod normalize;
pub mod requests;

// --- lane: LIFE ---
pub mod classification;
pub mod correct;
mod correction_authorization;
pub mod fixed_term;
pub mod fixed_term_options;
pub mod group_transfer;
pub mod guards;
pub mod hooks;
mod insert;
mod late;
mod lookups;
pub mod placement;
mod restored;
pub mod title_reason;
pub mod void;
mod void_body;
// --- lane: PEOPLE-READS-2 ---
pub mod bulk_selection;
pub mod events_page;
// --- lane: BE-EMP-UI ---
mod batch_undo;
pub mod bulk_history;
mod bulk_placement;
mod bulk_plan;
pub mod bulk_preview;
// --- lane: UX-R2 ENDS ---
pub mod close_plan;
// --- lane: PERF-BE ---
pub mod bulk_job;
mod bulk_job_read;
mod bulk_job_slot;
#[cfg(test)]
mod context_tests;
