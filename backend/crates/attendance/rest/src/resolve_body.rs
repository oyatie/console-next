// SPDX-License-Identifier: LicenseRef-Proprietary
//! The resolve request. Approved overtime arrives as whole minutes; decimal hours
//! from older clients are taken only when they make whole minutes.

use axum::http::StatusCode;
use console_attendance_domain::ResolutionAction;
use serde::Deserialize;

use crate::error::RestError;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ResolveBody {
    pub(crate) action: String,
    pub(crate) reason: String,
    pub(crate) linked_work_ref: Option<String>,
    pub(crate) ot_minutes: Option<i32>,
    pub(crate) ot_hours: Option<f64>,
}

fn invalid(message: &str) -> RestError {
    RestError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation",
        message.to_owned(),
    )
}

pub(crate) fn parse_resolve_action(action: &str) -> Result<ResolutionAction, RestError> {
    ResolutionAction::parse(action).map_err(|e| invalid(&e.to_string()))
}

/// Decimal hours read from the number's shortest decimal text, in integers:
/// whole minutes, or `None` (never rounded).
fn whole_minutes(hours: f64) -> Option<i32> {
    let text = hours.to_string();
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    if !whole.bytes().all(|b| b.is_ascii_digit()) || !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let scale = 10_i64.checked_pow(u32::try_from(fraction.len()).ok()?)?;
    let fraction = if fraction.is_empty() {
        0
    } else {
        fraction.parse::<i64>().ok()?
    };
    let scaled = whole
        .parse::<i64>()
        .ok()?
        .checked_mul(scale)?
        .checked_add(fraction)?;
    let minutes = scaled.checked_mul(60)?;
    (minutes % scale == 0)
        .then(|| i32::try_from(minutes / scale).ok())
        .flatten()
}

impl ResolveBody {
    /// The approved overtime in minutes: `ot_minutes`, or legacy `ot_hours` when
    /// it makes whole minutes. Both given must agree.
    pub(crate) fn overtime_minutes(&self) -> Result<Option<i32>, RestError> {
        let hours = self
            .ot_hours
            .map(|h| {
                whole_minutes(h)
                    .ok_or_else(|| invalid("ot_hours must be a whole number of minutes"))
            })
            .transpose()?;
        match (self.ot_minutes, hours) {
            (Some(m), Some(h)) if m != h => Err(invalid("ot_minutes and ot_hours disagree")),
            (minutes, hours) => Ok(minutes.or(hours)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ResolveBody;
    use serde_json::json;

    fn minutes(body: serde_json::Value) -> Option<Option<i32>> {
        let mut body = body;
        body["action"] = json!("APPROVE_OVERTIME");
        body["reason"] = json!("verified");
        serde_json::from_value::<ResolveBody>(body)
            .ok()?
            .overtime_minutes()
            .ok()
    }

    #[test]
    fn overtime_is_exact_minutes_and_hours_that_are_not_whole_minutes_are_refused() {
        assert_eq!(minutes(json!({ "ot_minutes": 80 })), Some(Some(80)));
        assert_eq!(minutes(json!({ "ot_hours": 1.5 })), Some(Some(90)));
        assert_eq!(minutes(json!({ "ot_hours": 1.1 })), Some(Some(66)));
        assert_eq!(minutes(json!({ "ot_hours": 0.25 })), Some(Some(15)));
        // 1.3333 hours is 79.998 minutes: refused, never rounded to 80.
        assert_eq!(minutes(json!({ "ot_hours": 1.3333 })), None);
        assert_eq!(minutes(json!({ "ot_hours": -1.5 })), None);
        assert_eq!(
            minutes(json!({ "ot_minutes": 90, "ot_hours": 1.5 })),
            Some(Some(90))
        );
        assert_eq!(minutes(json!({ "ot_minutes": 80, "ot_hours": 1.5 })), None);
        assert_eq!(minutes(json!({})), Some(None));
    }
}
