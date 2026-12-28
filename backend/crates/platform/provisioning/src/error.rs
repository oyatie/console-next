use console_kernel_core::KernelError;

#[derive(Debug, thiserror::Error)]
pub enum ProvisioningError {
    #[error("{0}")]
    TenantErase(&'static str),
    #[error("{0}")]
    OpsRecovery(&'static str),
    #[error("{0}")]
    PlatformOperator(&'static str),
    #[error("ops_recovery_hold_active")]
    OpsRecoveryHoldActive(Option<time::OffsetDateTime>),
    #[error("database error: {0}")]
    Sqlx(#[from] sqlx::Error),

    #[error("database helper error: {0}")]
    Db(#[from] console_platform_db::DbError),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("auth error: {0}")]
    Auth(#[from] console_platform_auth::AuthError),

    #[error("kernel error: {0}")]
    Kernel(#[from] KernelError),

    #[error("invalid roster: {0}")]
    InvalidRoster(String),

    #[error("unknown branch {region}/{branch} for roster phone {phone}")]
    UnknownBranch {
        phone: String,
        region: String,
        branch: String,
    },

    /// Generic OTP-redeem failure. Unknown and revoked both collapse to
    /// this single variant so the REST layer can surface one "invalid or expired"
    /// message without revealing which it was.
    #[error("invalid bootstrap credential")]
    InvalidBootstrapCredential,

    /// The right code, used at this time. Only whoever holds the code learns it.
    #[error("used bootstrap credential")]
    UsedBootstrapCredential(time::OffsetDateTime),

    /// The code is good, but it opens nothing before the person's first working day.
    #[error("the code opens nothing before the first working day")]
    CodeNotStarted(time::OffsetDateTime),

    /// The right code of an active account, too late. Only whoever holds the code learns it.
    #[error("expired bootstrap credential")]
    ExpiredBootstrapCredential,

    /// The code is good, but it opens only with the person's birth date and none came.
    #[error("the code also needs the birth date")]
    BirthDateRequired,

    /// A wrong birth date. The try it cost is written in the caller's transaction, so the
    /// caller commits before it answers, and answers as for a wrong code.
    #[error("invalid bootstrap credential")]
    WrongBirthDate,

    #[error("user already has a registered passkey")]
    UserAlreadyHasPasskey,

    #[error("user already has an active bootstrap credential")]
    ActiveBootstrapCredentialExists,

    #[error("not found: {0}")]
    NotFound(String),

    #[error("tenant_erased")]
    TenantErased {
        erased_at: time::OffsetDateTime,
        audit_rows_until: Option<time::OffsetDateTime>,
    },

    #[error("conflict: {0}")]
    Conflict(String),

    #[error("forbidden: {0}")]
    Forbidden(String),

    #[error("invalid input: {0}")]
    InvalidInput(String),

    #[error("only the tenant ops account may request a company-domain change")]
    DomainRequestForbidden,

    #[error("pending company-domain request changed concurrently")]
    DomainRequestConflict,

    /// Another tenant already uses the slug (UNIQUE `organizations.slug`).
    #[error("tenant slug is taken")]
    SlugTaken,

    /// The slug or name fails the `organizations` CHECKs.
    #[error("invalid tenant slug or name: {0}")]
    SlugInvalid(String),
}

/// Map a write to `organizations` (create or rename): 23505 → [`ProvisioningError::SlugTaken`],
/// 23514 → [`ProvisioningError::SlugInvalid`]; anything else stays a database fault.
pub(crate) fn map_org_write_error(err: sqlx::Error) -> ProvisioningError {
    match err.as_database_error().and_then(|db| db.code()).as_deref() {
        Some("23505") => ProvisioningError::SlugTaken,
        Some("23514") => ProvisioningError::SlugInvalid(
            "the slug is 3-40 lowercase letters, digits or hyphens, starting and ending with a letter or digit; the name is not empty".to_owned(),
        ),
        _ => ProvisioningError::Sqlx(err),
    }
}
