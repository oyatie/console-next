// SPDX-License-Identifier: LicenseRef-Proprietary
//! Tokens of a signed-in session, bounded by its refresh owner's deadline.
use console_kernel_core::AccessScope;
use uuid::Uuid;

use super::{AccessTokenInput, JwtIssuer};
use crate::AuthError;

/// What a session is good for beyond the roles it carries.
#[derive(Clone, Copy)]
pub(super) enum SessionKind {
    Ordinary,
    Enrollment,
    Former(i64),
}

impl JwtIssuer {
    /// Mint ordinary runtime access, preserving explicit scope and bounded by
    /// the refresh owner's deadline. Scope never replaces the home Company.
    pub fn issue_session_access_token(
        &self,
        input: AccessTokenInput,
        access_scope: Option<AccessScope>,
        group_roles: Vec<String>,
        family_id: Uuid,
        deadline: time::OffsetDateTime,
    ) -> Result<String, AuthError> {
        self.session_access_token(
            input,
            access_scope,
            group_roles,
            family_id,
            deadline,
            SessionKind::Ordinary,
        )
    }

    /// [`Self::issue_session_access_token`] for an OTP-derived enrollment
    /// family: the token carries `enrollment = true`, which confines it to the
    /// enrollment surface until a fresh passkey sign-in.
    pub fn issue_enrollment_session_access_token(
        &self,
        input: AccessTokenInput,
        group_roles: Vec<String>,
        family_id: Uuid,
        deadline: time::OffsetDateTime,
    ) -> Result<String, AuthError> {
        self.session_access_token(
            input,
            None,
            group_roles,
            family_id,
            deadline,
            SessionKind::Enrollment,
        )
    }

    /// [`Self::issue_session_access_token`] for somebody who has left, never beyond the end of that access and never
    /// with a role, a branch or a grant.
    pub fn issue_former_session_access_token(
        &self,
        mut input: AccessTokenInput,
        family_id: Uuid,
        deadline: time::OffsetDateTime,
        until: time::OffsetDateTime,
    ) -> Result<String, AuthError> {
        input.roles.clear();
        input.branches.clear();
        input.feature_grants.clear();
        self.session_access_token(
            input,
            None,
            Vec::new(),
            family_id,
            deadline.min(until),
            SessionKind::Former(until.unix_timestamp()),
        )
    }

    fn session_access_token(
        &self,
        input: AccessTokenInput,
        access_scope: Option<AccessScope>,
        group_roles: Vec<String>,
        family_id: Uuid,
        deadline: time::OffsetDateTime,
        kind: SessionKind,
    ) -> Result<String, AuthError> {
        let ttl = self
            .settings
            .access_token_ttl
            .min(deadline - input.issued_at);
        if (input.issued_at + ttl).unix_timestamp()
            <= time::OffsetDateTime::now_utc().unix_timestamp()
        {
            return Err(AuthError::Jwt(
                jsonwebtoken::errors::ErrorKind::ExpiredSignature.into(),
            ));
        }
        self.issue_access_token_inner(
            input,
            ttl,
            access_scope,
            group_roles,
            None,
            None,
            None,
            None,
            Some(family_id),
            kind,
        )
    }
}
