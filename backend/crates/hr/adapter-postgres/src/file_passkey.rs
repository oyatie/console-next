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
use crate::directory::read_export::log_refusal;
use crate::rrn::govern::{required, verify_binding};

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
