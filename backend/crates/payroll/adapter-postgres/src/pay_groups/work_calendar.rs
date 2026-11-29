// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::PgPayrollError;
use console_kernel_core::{KernelError, OrgId};
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

pub(super) struct WorkCalendar {
    weekends: Vec<i16>,
    holidays: Vec<Date>,
}
impl WorkCalendar {
    pub(super) async fn load(
        tx: &mut Transaction<'_, Postgres>,
        org: OrgId,
        group_id: Uuid,
    ) -> Result<Option<Self>, PgPayrollError> {
        let weekends: Option<Vec<i16>> = sqlx::query_scalar(
            "SELECT c.weekend_isodays FROM pay_groups g
             JOIN legal_entities e ON e.org_id=g.org_id AND e.id=g.legal_entity_id
             LEFT JOIN workplaces w ON w.org_id=e.org_id AND w.id=e.primary_workplace_id
             JOIN lifecycle_country_packs p ON p.time_zone=COALESCE(w.time_zone,e.time_zone)
               OR (COALESCE(w.time_zone,e.time_zone) IS NULL AND p.is_default)
             JOIN access_log_review_calendar c ON c.time_zone=p.time_zone
             WHERE g.org_id=$1 AND g.id=$2",
        )
        .bind(org.as_uuid())
        .bind(group_id)
        .fetch_optional(tx.as_mut())
        .await?;
        let Some(weekends) = weekends else {
            return Ok(None);
        };
        let holidays: Vec<Date> = sqlx::query_scalar(
            "SELECT holiday_date FROM attendance_public_holidays ORDER BY holiday_date",
        )
        .fetch_all(tx.as_mut())
        .await?;
        Ok(Some(Self { weekends, holidays }))
    }
    pub(super) fn business_day(&self, day: Date) -> Result<bool, KernelError> {
        if !self
            .holidays
            .iter()
            .any(|holiday| holiday.year() == day.year())
        {
            return Err(
                KernelError::unavailable("holiday calendar year is not loaded")
                    .with_code("holiday_calendar_missing"),
            );
        }
        let iso_day = i16::from(day.weekday().number_days_from_monday()) + 1;
        Ok(!self.weekends.contains(&iso_day) && !self.holidays.contains(&day))
    }
}
