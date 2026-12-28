//! The pilot access model (decision #26; access-model AX-2, AX-3 and the
//! grant loader): tenant roles are bundles of domain × level lines, grants are
//! account × role × scope node × dates, and Cedar decides. No role names, no
//! presets, no seeds.

pub mod catalog;
pub mod cedar;
mod cedar_schema;
mod dept;
pub mod enforced;
pub mod exit;
mod exit_readers;
mod former;
mod give_back;
pub mod leaver;
pub mod load;
mod load_attach;
pub mod model;
pub mod project;
pub mod tags;

#[cfg(test)]
mod cedar_tests;
#[cfg(test)]
mod project_tests;
#[cfg(test)]
mod tests;

pub use catalog::{
    CatalogError, Domain, Level, action_group, normalize_levels, parse_action_group,
};
pub use cedar::{AccessEngineError, AccessSlice};
pub use enforced::{enforced, enforced_at};
pub use exit::{CredentialSweep, ExitRevocation, revoke_privileged_access, sweep_credentials_tx};
pub use former::end_former_login;
pub use give_back::{give_back_access, hired_again_tx, ops_holding_ended_tx, reopen_for_rehire_tx};
pub use leaver::{
    LeavingHolder, end_holding_tx, has_left_tx, last_shift_open_tx, leaving_last_holder_tx,
    only_hands_over_tx, other_holder_stays_tx, work_day,
};
pub use load::{
    dept_path, dept_paths_of, load_access_ceiling_subject, load_access_subject,
    load_active_access_slice, load_tenant_phase, lock_access_subject, scope_path,
};
pub use model::{
    AccessSubject, Enforcement, GrantState, HeldGrant, NodeKind, NodePath, NodeRef, RoleLine,
    ScopeGrant, union_branches,
};
pub use project::{AccessSnapshot, Projection, project, project_with_access};
pub use tags::{tag, tagged};
