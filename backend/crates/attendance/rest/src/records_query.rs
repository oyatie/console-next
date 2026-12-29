// SPDX-License-Identifier: LicenseRef-Proprietary
//! Query parameter structs for attendance record read endpoints.

use console_attendance_adapter_postgres::RECORDS_PAGE_LIMIT;
use console_attendance_application::records_read::ClockDifferenceFilter;
use console_attendance_domain::records::Mark;
use serde::Deserialize;
use uuid::Uuid;

use crate::RestError;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Rows {
    All,
    ClockedIn,
    Waiting,
    Others,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DaysQuery {
    pub(crate) date: String,
    #[serde(default)]
    pub(crate) legal_entity_id: Option<Uuid>,
    pub(crate) workplace_id: Option<Uuid>,
    pub(crate) unit_id: Option<Uuid>,
    pub(crate) issues_only: Option<bool>,
    pub(crate) no_schedule_only: Option<bool>,
    pub(crate) rows: Option<Rows>,
    pub(crate) mark: Option<Mark>,
    pub(crate) cursor: Option<Uuid>,
    pub(crate) limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MonthQuery {
    pub(crate) month: String,
    #[serde(default)]
    pub(crate) legal_entity_id: Option<Uuid>,
    pub(crate) workplace_id: Option<Uuid>,
    pub(crate) unit_id: Option<Uuid>,
    pub(crate) clock_difference: Option<ClockDifferenceFilter>,
    pub(crate) cursor: Option<Uuid>,
    pub(crate) limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PersonMonthQuery {
    pub(crate) month: String,
}

/// A page length nobody may ask for is refused, not cut.
pub(crate) fn read_limit(limit: Option<usize>) -> Result<Option<usize>, RestError> {
    if limit.is_some_and(|limit| !(1..=RECORDS_PAGE_LIMIT).contains(&limit)) {
        return Err(RestError::malformed_query());
    }
    Ok(limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_month_queries_treat_legal_entity_id_as_optional() {
        let days_plain: DaysQuery = serde_json::from_str(r#"{"date":"2026-10-06"}"#).unwrap();
        assert!(days_plain.legal_entity_id.is_none());
        let entity = Uuid::new_v4();
        let days_scoped: DaysQuery = serde_json::from_str(&format!(
            r#"{{"date":"2026-10-06","legal_entity_id":"{entity}"}}"#
        ))
        .unwrap();
        assert_eq!(days_scoped.legal_entity_id, Some(entity));

        let folded: DaysQuery =
            serde_json::from_str(r#"{"date":"2026-10-06","rows":"clocked_in"}"#).unwrap();
        assert!(matches!(folded.rows, Some(Rows::ClockedIn)));

        let month_plain: MonthQuery = serde_json::from_str(r#"{"month":"2026-10"}"#).unwrap();
        assert!(month_plain.legal_entity_id.is_none());
        let month_scoped: MonthQuery = serde_json::from_str(&format!(
            r#"{{"month":"2026-10","legal_entity_id":"{entity}"}}"#
        ))
        .unwrap();
        assert_eq!(month_scoped.legal_entity_id, Some(entity));
    }
}
