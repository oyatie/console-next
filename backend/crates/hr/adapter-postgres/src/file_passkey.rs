// SPDX-License-Identifier: LicenseRef-Proprietary
//! The passkey of a file with people's birth dates, sexes, phones or addresses: given once per
//! file, bound to that file and used up by the record of its download.

use console_platform_auth::{
    MobilePasskeyStepUpBinding, MobilePasskeyStepUpEnvelope, MobileStepUpActionKind, PasskeyService,
};
use console_platform_authz::Principal;
use http::{HeaderMap, StatusCode};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::HrError;
use crate::digest::sha256_hex;
use crate::directory::read_export_log::log_refusal;
use crate::rrn::govern::{not_authorized, required, verify_binding};

/// Holds the assertion as JSON: a file is read with a GET, which has no body.
pub const FILE_PASSKEY_HEADER: &str = "x-passkey-assertion";

#[derive(Default)]
pub struct FilePasskey {
    pub proof: Option<MobilePasskeyStepUpEnvelope>,
    pub passkeys: Option<PasskeyService>,
}

impl FilePasskey {
    pub fn from_headers(
        headers: &HeaderMap,
        passkeys: Option<PasskeyService>,
    ) -> Result<Self, HrError> {
        let proof = (headers.get(FILE_PASSKEY_HEADER))
            .map(|value| serde_json::from_slice(value.as_bytes()))
            .transpose()
            .map_err(|_| HrError::validation("X-Passkey-Assertion must be an assertion as JSON"))?;
        Ok(Self { proof, passkeys })
    }

    /// Refuses a download that brings no assertion for `file`, before anything is read for it.
    pub(crate) fn expect(&self, file: &[&str]) -> Result<(), HrError> {
        let proof = self.proof.as_ref().ok_or_else(required)?;
        if proof.binding == file_binding(file) {
            Ok(())
        } else {
            Err(not_authorized())
        }
    }

    /// Uses the assertion up in the transaction that records the download of `file`.
    pub(crate) async fn verify(
        self,
        tx: &mut Transaction<'_, Postgres>,
        principal: &Principal,
        file: &[&str],
    ) -> Result<(), HrError> {
        let (Some(proof), Some(passkeys)) = (self.proof, self.passkeys) else {
            return Err(required());
        };
        verify_binding(tx, principal, file_binding(file), proof, &passkeys).await
    }

    /// A page after the first of `file`: the assertion its first page used up holds for the rest.
    pub(crate) async fn verify_next(
        self,
        tx: &mut Transaction<'_, Postgres>,
        principal: &Principal,
        file: &[&str],
    ) -> Result<(), HrError> {
        let proof = self.proof.ok_or_else(required)?;
        let binding = file_binding(file);
        let given: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM step_up_assertions WHERE ceremony_id = $1 AND org_id = $2 \
               AND user_id = $3 AND action_kind = $4 AND object_id = $5 AND payload_hash = $6 \
               AND asserted_at > now() - interval '10 minutes')",
        )
        .bind(proof.assertion.ceremony_id)
        .bind(*principal.org_id.as_uuid())
        .bind(*principal.user_id.as_uuid())
        .bind(binding.action_kind.as_wire())
        .bind(binding.object_id)
        .bind(binding.payload_hash)
        .fetch_one(tx.as_mut())
        .await?;
        if given { Ok(()) } else { Err(not_authorized()) }
    }
}

/// `done`, with a download refused for its passkey put in the access log as `view` describes it.
pub(crate) async fn or_logged<T>(
    done: Result<T, HrError>,
    pool: &PgPool,
    principal: &Principal,
    mut view: Value,
) -> Result<T, HrError> {
    if let Err(error) = &done
        && error.status == StatusCode::UNAUTHORIZED
    {
        view["code"] = json!(error.code);
        log_refusal(pool, principal, view).await?;
    }
    done
}

/// `file`: where it is taken out, then what makes it this file and no other.
#[must_use]
pub fn file_binding(file: &[&str]) -> MobilePasskeyStepUpBinding {
    MobilePasskeyStepUpBinding::bound(
        MobileStepUpActionKind::PiiReveal,
        Uuid::nil(),
        sha256_hex(file.join("\n").as_bytes()),
    )
}
