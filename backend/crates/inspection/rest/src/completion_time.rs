// SPDX-License-Identifier: LicenseRef-Proprietary
use console_inspection_domain::InspectionRoundOutcome;
use serde::Deserialize;
use time::OffsetDateTime;

#[derive(Debug, Deserialize)]
pub(super) struct CompleteRoundRequest {
    pub(super) outcome: InspectionRoundOutcome,
    pub(super) completed_at: Option<CompletionTime>,
    pub(super) findings: String,
    pub(super) note: Option<String>,
}

// Earlier clients sent time's tuple representation. Accept it alongside the published RFC 3339 string.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(super) enum CompletionTime {
    Rfc3339(#[serde(with = "time::serde::rfc3339")] OffsetDateTime),
    Legacy(OffsetDateTime),
}

impl CompletionTime {
    pub(super) fn value(self) -> OffsetDateTime {
        match self {
            Self::Rfc3339(value) | Self::Legacy(value) => value,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::CompleteRoundRequest;
    use serde_json::{Value, json};
    use time::macros::datetime;

    #[test]
    fn completion_accepts_rfc3339_and_existing_tuple_clients() {
        let instant = datetime!(2026-11-29 21:00 +09:00);
        let parse = |completed_at: Value| {
            serde_json::from_value::<CompleteRoundRequest>(json!({
                "outcome": "COMPLETED", "findings": "Checked", "completed_at": completed_at
            }))
        };
        for value in [json!("2026-11-29T21:00:00+09:00"), json!(instant)] {
            assert_eq!(parse(value).unwrap().completed_at.unwrap().value(), instant);
        }
        assert!(parse(Value::Null).unwrap().completed_at.is_none());
        assert!(parse(json!("yesterday")).is_err());
    }
}
