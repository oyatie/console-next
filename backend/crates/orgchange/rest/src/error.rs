use crate::*;

/// A refusal of an org-change command, as its routes answer it.
pub struct RestError {
    status: StatusCode,
    code: &'static str,
    message: String,
    /// Machine-readable reasons (`ErrorBody.error.reasons`), e.g. the blocker
    /// codes of a `preflight_blocked` refusal. Omitted when empty.
    reasons: Vec<String>,
    current_version: Option<String>,
}

impl RestError {
    pub(crate) fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            reasons: Vec::new(),
            current_version: None,
        }
    }

    /// The machine-readable code of the refusal.
    #[must_use]
    pub fn code(&self) -> &'static str {
        self.code
    }

    pub(crate) fn internal(message: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", message)
    }

    /// A decisions #18 refusal answers with its own code (the console keys
    /// the message by it); every other error keeps its generic code.
    fn coded(mut self, code: Option<&'static str>) -> Self {
        if let Some(code) = code.filter(|c| {
            ORG_STRUCTURE_CODES.contains(c)
                || ORG_CHANGE_CODES.contains(c)
                || matches!(
                    *c,
                    "lifecycle.refuse.withdrawn"
                        | "lifecycle.refuse.merge_not_allowed"
                        | "lifecycle.refuse.stale_version"
                )
        }) {
            self.code = code;
        }
        self
    }

    pub(crate) fn kernel(e: KernelError) -> Self {
        let code = e.code;
        let refusal = match e.kind {
            ErrorKind::Validation => {
                Self::new(StatusCode::UNPROCESSABLE_ENTITY, "validation", e.message)
            }
            ErrorKind::NotFound => Self::new(StatusCode::NOT_FOUND, "not_found", e.message),
            ErrorKind::Forbidden => Self::new(StatusCode::FORBIDDEN, "forbidden", e.message),
            ErrorKind::Conflict | ErrorKind::InvalidTransition => {
                Self::new(StatusCode::CONFLICT, "conflict", e.message)
            }
            ErrorKind::Unavailable => {
                Self::new(StatusCode::SERVICE_UNAVAILABLE, "unavailable", e.message)
            }
            ErrorKind::Internal => {
                Self::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.message)
            }
        };
        refusal.coded(code)
    }

    pub(crate) fn store(e: PgOrgChangeError) -> Self {
        if let PgOrgChangeError::StaleVersion(version) = e {
            let mut refusal = Self::new(
                StatusCode::CONFLICT,
                "lifecycle.refuse.stale_version",
                "org change version is stale",
            );
            refusal.current_version = Some(version);
            return refusal;
        }
        if matches!(&e, PgOrgChangeError::Domain(k) if k.code == Some("step_up_failed")) {
            return Self::new(
                StatusCode::UNAUTHORIZED,
                "step_up_failed",
                "Identity verification failed. Verify again to approve this step.",
            );
        }
        if matches!(&e, PgOrgChangeError::Domain(k) if k.code == Some("passkey_step_up_required")) {
            return Self::new(
                StatusCode::PRECONDITION_REQUIRED,
                "passkey_step_up_required",
                "This tenant approves org changes with a fresh passkey. Approve it from the approvals inbox.",
            );
        }
        let message = e.message();
        let code = match &e {
            PgOrgChangeError::Domain(k) | PgOrgChangeError::Frozen(k) => k.code,
            _ => None,
        };
        if let PgOrgChangeError::PreflightBlocked(codes) = e {
            let mut refusal = Self::new(StatusCode::CONFLICT, "preflight_blocked", message);
            refusal.reasons = codes;
            return refusal;
        }
        let refusal = match e.kind() {
            ErrorKind::Validation => {
                Self::new(StatusCode::UNPROCESSABLE_ENTITY, "validation", message)
            }
            ErrorKind::NotFound => Self::new(StatusCode::NOT_FOUND, "not_found", message),
            ErrorKind::Forbidden => Self::new(StatusCode::FORBIDDEN, "forbidden", message),
            ErrorKind::Conflict | ErrorKind::InvalidTransition => {
                Self::new(StatusCode::CONFLICT, "conflict", message)
            }
            ErrorKind::Unavailable => {
                Self::new(StatusCode::SERVICE_UNAVAILABLE, "unavailable", message)
            }
            ErrorKind::Internal => {
                Self::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", message)
            }
        };
        refusal.coded(code)
    }
}

impl IntoResponse for RestError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(if let Some(version) = self.current_version {
                // Opaque decision versions must not replace ErrorBody's legacy numeric version.
                json!({"error":{"code":self.code,"message":self.message,"details":{"current_version":version}}})
            } else if self.reasons.is_empty() {
                json!({"error":{"code":self.code,"message":self.message}})
            } else {
                json!({"error":{"code":self.code,"message":self.message,"reasons":self.reasons}})
            }),
        )
            .into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changed_consent_is_a_stale_read_instead_of_a_failed_passkey() {
        let error = RestError::store(PgOrgChangeError::Domain(
            KernelError::conflict("sole-holder consent changed")
                .with_code("lifecycle.refuse.stale_version"),
        ));
        assert_eq!(error.status, StatusCode::CONFLICT);
        assert_eq!(error.code, "lifecycle.refuse.stale_version");
        let invalid = RestError::store(PgOrgChangeError::Domain(
            KernelError::forbidden("invalid assertion").with_code("step_up_failed"),
        ));
        assert_eq!(invalid.status, StatusCode::UNAUTHORIZED);
        assert_eq!(invalid.code, "step_up_failed");
    }

    #[test]
    fn freeze_window_refusal_emits_structured_code() {
        let frozen = RestError::store(PgOrgChangeError::Frozen(
            KernelError::conflict("period closed")
                .with_code(console_orgchange_domain::EFFECTIVE_DATE_FROZEN),
        ));
        assert_eq!(frozen.status, StatusCode::CONFLICT);
        assert_eq!(frozen.code, "effective_date_frozen");
    }

    #[test]
    fn stale_draft_version_returns_conflict_with_current_version() {
        let stale = RestError::store(PgOrgChangeError::StaleVersion("v2".into()));
        assert_eq!(stale.status, StatusCode::CONFLICT);
        assert_eq!(stale.code, "lifecycle.refuse.stale_version");
        assert_eq!(stale.current_version.as_deref(), Some("v2"));
    }
}
