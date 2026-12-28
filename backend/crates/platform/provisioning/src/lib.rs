//! Bulk roster provisioning and passkey cold-start.

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod birth_date_failures;
mod bootstrap;
mod catalog;
mod dev_principal;
mod error;
mod first_enrollment;
mod lost_phone;
mod onboarding;
pub mod ops_self_recovery;
mod platform;
mod roster;

pub use birth_date_failures::*;
pub use bootstrap::*;
pub use dev_principal::*;
pub use error::*;
pub use first_enrollment::*;
pub use lost_phone::*;
pub use platform::*;
pub use roster::*;
