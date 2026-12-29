//! Shared kernel for the maintenance/rental FSM backend.
//!
//! Layering contract: everything depends inward on this crate; this crate
//! depends on nothing in the workspace. Pure data and logic only — no async
//! runtime, no sqlx, no axum (enforced by the CI layer-boundary gate, T0.2).
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod access_scope;
pub mod audit;
pub mod branch;
pub mod clock;
pub mod error;
pub mod ids;
pub mod kr;
pub mod named_row;
pub mod personal_data;
pub mod policy_value;
pub mod price_intel;
pub mod redact;
pub mod tenant_phase;
pub mod timestamp;
pub mod trace;
pub mod transition;
pub mod validation;

pub use access_scope::{
    AccessScope, AccessScopeLevel, BranchAudience, BranchProjection, ScopeNodeId,
};
pub use audit::{
    ActorKind, AuditAction, AuditClassification, AuditCommandContext, AuditEvent, AuditOutcome,
    AuditRequestContext, AuditSource,
};
pub use branch::BranchScope;
pub use clock::{Clock, FixedClock, SystemClock, rfc3339};
pub use error::{ErrorKind, ErrorType, KernelError};
pub use ids::*;
pub use policy_value::{EffectivePeriod, OfficialSource, Resolved, SettingVersionId};
pub use price_intel::{Confidence, PriceIntelResult, compute_price_intel};
pub use redact::RedactedPhone;
pub use tenant_phase::{ChangeMode, TenantPhase, WriteClass};
pub use trace::TraceContext;
pub use transition::{Transition, TransitionError};
pub use validation::{
    ADDRESS_MAX_CHARS, CITY_MAX_CHARS, CONTACT_EMAIL_MAX_CHARS, CONTACT_NAME_MAX_CHARS,
    CONTACT_PHONE_MAX_CHARS, CUSTOMER_SITE_NAME_MAX_CHARS, DEFAULT_GEOFENCE_RADIUS_M,
    POSTAL_CODE_MAX_CHARS, PROVINCE_MAX_CHARS, haversine_meters, haversine_meters_f64,
    validate_bounded_text, validate_coordinate_pair, validate_latitude, validate_longitude,
};

/// Canonical timestamp type for the whole system (UTC, RFC 3339 on the wire).
pub type Timestamp = time::OffsetDateTime;

/// Canonical calendar-date type (no time-of-day, no zone), e.g. a leave span.
pub type Date = time::Date;
