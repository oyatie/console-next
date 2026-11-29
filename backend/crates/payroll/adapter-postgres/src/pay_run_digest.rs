// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{PayRunCommand, PayRunQuery};
use sha2::{Digest, Sha256};

/// The 32 bytes the `payload_digest` CHECK is sized for.
///
/// Every field is hashed in a fixed order from TYPED values, never from a
/// `serde_json::Value`: `serde_json` resolves with `preserve_order` in this
/// workspace, so a `Value` serialises its object keys in INSERTION order and two
/// payloads that compare EQUAL serialise to different bytes. The retry a client
/// performs after a timeout must digest to the same 32 bytes, or it comes back
/// as a [`super::PayRunError::DigestConflict`] instead of the documented replay.
/// `None` and `Some("")` are separated by a tag byte, so an absent reason and a
/// blank one are not the same command.
pub(super) fn payload_digest(command: &PayRunCommand) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(command.org_id.as_uuid().as_bytes());
    hasher.update(command.command_id.as_uuid().as_bytes());
    hasher.update(command.actor_id.as_uuid().as_bytes());
    hasher.update(command.query.target().as_str().as_bytes());
    hasher.update(command.query.run_id().as_bytes());
    let fields: Vec<Option<String>> = match &command.query {
        PayRunQuery::CreateRun {
            period_start,
            period_end,
            connector,
            job,
            ..
        } => vec![
            Some(period_start.to_string()),
            Some(period_end.to_string()),
            connector.clone(),
            job.clone(),
        ],
        PayRunQuery::SubmitRun { .. } => Vec::new(),
        PayRunQuery::DecideRun {
            decision, reason, ..
        } => vec![Some(decision.clone()), reason.clone()],
    };
    for field in fields {
        match field {
            Some(value) => {
                hasher.update([1_u8]);
                hasher.update((value.len() as u64).to_be_bytes());
                hasher.update(value.as_bytes());
            }
            None => hasher.update([0_u8]),
        }
    }
    hasher.finalize().into()
}
