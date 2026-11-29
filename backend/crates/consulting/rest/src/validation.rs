// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{KernelError, RestError};

pub(super) fn allowed(from: &str, to: &str) -> bool {
    matches!(
        (from, to),
        ("DRAFT", "PROPOSED")
            | ("PROPOSED", "APPROVED")
            | ("APPROVED", "IMPLEMENTED")
            | ("IMPLEMENTED", "MEASURED")
            | ("MEASURED", "SUSTAINED")
            | ("MEASURED", "CORRECTIVE")
    )
}
pub(super) fn required(value: &str, field: &str) -> Result<(), RestError> {
    if value.trim().is_empty() {
        Err(RestError::kernel(KernelError::validation(format!(
            "{field} is required"
        ))))
    } else {
        Ok(())
    }
}
