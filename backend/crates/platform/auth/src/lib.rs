//! Authentication platform crate.
//!
//! T0.5 covers server-side passkey ceremonies, ES256 access JWTs, rotating
//! refresh-token families, and static app-link metadata for the RP domain.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod account;
mod error;
pub mod idle;
mod jwt;
mod jwt_keys;
mod refresh;
mod refresh_audit;
mod sign_in_id;
mod verified_step_up;
mod webauthn;
mod well_known;

pub use account::{
    Login, SignInChange, authentication_time_tx, delete_self_passkey_tx, end_own_sessions_tx,
    lock_account_tx, lock_login_tx, tell_sign_in_change_tx,
};
pub use error::AuthError;
pub use jwt::{
    AccessClaims, AccessTokenInput, ActorSession, JwtIssuer, JwtSettings, TenantAccessContext,
};
pub use jwt_keys::JwtVerifier;
pub use refresh::{
    REFRESH_REUSE_GRACE, RefreshRotation, RefreshSuccessorKey, RefreshToken, RefreshTokenIssue,
    RefreshTokenStore, RefreshTokenUseError,
};
pub use sign_in_id::{
    SIGN_IN_ALIAS_DAYS, current_sign_in_id, normalize_company_domain, normalize_login,
    normalize_sign_in_id,
};
pub use verified_step_up::VerifiedStepUp;
pub use webauthn::{
    AuthenticationCeremony, AuthenticationOutcome, MobilePasskeyStepUpAssertion,
    MobilePasskeyStepUpBinding, MobilePasskeyStepUpEnvelope, MobilePasskeyStepUpVerificationError,
    MobileStepUpActionKind, MobileStepUpBindingError, PasskeyAuthenticationCredential,
    PasskeyRegistrationCredential, PasskeyRegistrationStart, PasskeyService, RegistrationCeremony,
    StoredPasskey, WebauthnSettings, user_has_passkey,
};
/// Shared fresh passkey step-up assertion payload across REST surfaces.
pub type StepUpAssertionRequest = MobilePasskeyStepUpAssertion;
pub use well_known::{
    AndroidAssetLinksConfig, AppleAppSiteAssociationConfig, WELL_KNOWN_AASA_PATH,
    WELL_KNOWN_ASSETLINKS_PATH, android_assetlinks_json, apple_app_site_association_json,
};
