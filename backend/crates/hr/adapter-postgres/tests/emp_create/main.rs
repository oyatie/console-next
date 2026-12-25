#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! EMP-CREATE: registration with the EMP-MODEL facts, on a `console_rt` pool
//! (the 0256 grants and RLS are what is proved), and its pure rules.

mod bulk_job;
mod bulk_job_access;
mod bulk_job_control;
mod bulk_job_enterprise;
mod bulk_job_exit;
mod bulk_job_exit_live;
mod bulk_job_exit_scoped;
mod bulk_job_retry;
mod bulk_job_selection;
mod change_set_commit_reads;
mod dates;
mod fixture;
mod hire_follow;
mod hire_follow_assignment;
mod hire_follow_reads;
mod hire_follow_refusals;
mod hire_follow_transfer;
mod hire_follow_unrecorded;
#[allow(dead_code)]
#[path = "../support/lifecycle_grant.rs"]
mod lifecycle_grant;
mod minimum;
mod register;
mod register_inbox;
#[path = "../support/registration_hires.rs"]
mod registration_hires;
#[path = "../support/rows_read.rs"]
mod rows_read;
mod rules;
mod void;
mod void_bulk;
mod void_bulk_reads;
mod void_destroy_catalog;
mod void_destroy_scope;
mod void_governed;
mod void_linked;
mod void_merged;
mod void_race;
mod void_setup_reason;
