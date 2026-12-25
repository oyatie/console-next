// SPDX-License-Identifier: LicenseRef-Proprietary
//! Three people of one pay group and their attendance in its own store.
use super::*;
use console_attendance_application::CloseMonth;
use console_attendance_domain::schedule::{DayKind, HolidayRule};
use time::Date;

pub(super) struct Shop {
    pub(super) w: attendance::World,
    pub(super) pool: PgPool,
    pub(super) rt: PgPool,
    pub(super) keys: Keys,
    pub(super) token: String,
    pub(super) decider: String,
    pub(super) group: Uuid,
}

pub(super) fn month_from_now(count: i32) -> Date {
    let today = (OffsetDateTime::now_utc() + Duration::hours(9)).date();
    let month = i32::from(u8::from(today.month())) - 1 + count;
    let first = u8::try_from(month.rem_euclid(12) + 1).unwrap();
    Date::from_calendar_date(
        today.year() + month.div_euclid(12),
        first.try_into().unwrap(),
        1,
    )
    .unwrap()
}

pub(super) fn last_of(month: Date) -> Date {
    let days = month.month().length(month.year());
    month.replace_day(days).unwrap()
}

/// What payroll has on record of a wage by the hour.
pub(super) fn hourly_wage(w: &attendance::World, who: Uuid, from: Date) -> String {
    format!(
        "INSERT INTO employee_contract_wages (org_id, employee_id, effective_from, wage_kind, amount_won, monthly_standard_hours, created_by) \
         VALUES ('{}', '{who}', '{from}', 'HOURLY', 12000, 209, '{}');",
        w.org, w.admin
    )
}

pub(super) fn contract(w: &attendance::World, who: Uuid, unit: &str, from: Date) -> String {
    format!(
        "INSERT INTO employee_contracts (org_id, employee_id, command_id, kind, start_date, wage_won, pay_unit, weekly_minutes, created_by) \
         VALUES ('{}', '{who}', gen_random_uuid(), 'OPEN_ENDED', '{from}', 12000, '{unit}', 2400, '{}');",
        w.org, w.admin
    )
}

pub(super) fn paper() -> Evidence {
    Evidence {
        kind: EvidenceKind::PaperSheet,
        note: None,
        confirmer_employee_id: None,
    }
}

/// The first weekday from the 25th of next month on: a public holiday everyone works.
pub(super) fn holiday() -> Date {
    let days = (25..=27).map(|day| month_from_now(1).replace_day(day).unwrap());
    days.filter(|day| day.weekday().number_days_from_monday() < 5)
        .min()
        .unwrap()
}

/// Everyone works Monday to Friday, 9 to 6, and from next month on public holidays too. Payroll
/// has the first on record as paid by the hour, whatever their contract and profile say. The
/// second is paid by the month, and nothing is on record of how the third is paid.
pub(super) async fn shop(pool: PgPool) -> Shop {
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let w = attendance::world(pool.clone()).await;
    let hr = w.hr();
    let office = attendance::office("Office");
    let created = w
        .store
        .create_pattern(&hr, &attendance::key(), office)
        .await;
    let since = month_from_now(-3);
    let input = attendance::assign(Level::LegalEntity, w.entity, created.unwrap().0.id, since);
    let assigned = w
        .store
        .assign_schedule(&hr, &attendance::key(), input)
        .await;
    assigned.unwrap();
    let mut shifts = attendance::office("Holidays too");
    shifts.holiday_rule = Some(HolidayRule::Work);
    let created = w
        .store
        .create_pattern(&hr, &attendance::key(), shifts)
        .await;
    let next = month_from_now(1);
    let input = attendance::assign(Level::LegalEntity, w.entity, created.unwrap().0.id, next);
    let assigned = w
        .store
        .assign_schedule(&hr, &attendance::key(), input)
        .await;
    assigned.unwrap();
    let mut pay = format!(
        "INSERT INTO attendance_public_holidays (holiday_date, name, kind, basis, edition) \
         VALUES ('{}', 'Holiday', 'NATIONAL', 'test', 'test') ON CONFLICT DO NOTHING;",
        holiday()
    );
    pay.push_str(&contract(&w, w.people[0], "MONTHLY", since));
    pay.push_str(&hourly_wage(&w, w.people[0], since));
    for who in &w.people[..2] {
        pay.push_str(&format!(
            "INSERT INTO employee_employment_profiles (org_id, employee_id, employment_type, phone_e164, base_pay, base_pay_won, pay_unit, \
             idempotency_key, request_hash, created_by) VALUES ('{}', '{who}', 'REGULAR', '+821000000000', 3000000, 3000000, 'MONTHLY', \
             '{who}', repeat('0', 64), '{}');",
            w.org, w.admin
        ));
    }
    // The last known statutory rates go on, in whichever year this runs.
    pay.push_str(
        "UPDATE payroll_statutory_rates r SET effective_to_exclusive = NULL WHERE effective_to_exclusive = \
         (SELECT max(effective_to_exclusive) FROM payroll_statutory_rates m WHERE m.code = r.code);",
    );
    attendance::seed(&pool, pay).await;
    let group = sqlx::query_scalar("INSERT INTO pay_groups (org_id,id,legal_entity_id,name,pay_date_rule,base_period,variable_period,proration,channel,sensitive,pay_basis_allowed) VALUES ($1,gen_random_uuid(),$2,'Everyone','{\"day\":25,\"month_offset\":0,\"non_business_day\":\"PREVIOUS\"}','{\"start_day\":\"FIRST\",\"month_offset\":0}','{\"start_day\":\"FIRST\",\"month_offset\":0}','CALENDAR_DAYS','ATTESTATION_ONLY',false,ARRAY['MONTHLY','HOURLY']) RETURNING id")
        .bind(w.org).bind(w.entity).fetch_one(&pool).await.unwrap();
    let keys = Keys::generate();
    let rt = runtime_role_pool(&pool).await;
    let mut tokens = Vec::new();
    for _ in 0..2 {
        let user = seed_user(&pool, org, "EXECUTIVE", None).await;
        pay_view::grant_manage(&pool, org, user, None).await;
        tokens.push(keys.token(&pool, user, org, "EXECUTIVE").await);
    }
    let (decider, token) = (tokens.remove(1), tokens.remove(0));
    Shop {
        w,
        pool,
        rt,
        keys,
        token,
        decider,
        group,
    }
}

impl Shop {
    /// The planned work days from `from` to `to`.
    pub(super) async fn work_days(&self, from: Date, to: Date) -> Vec<Date> {
        let mut found = Vec::new();
        let mut month = from.replace_day(1).unwrap();
        while month <= to {
            let text = month.to_string()[..7].to_owned();
            let read = self
                .w
                .store
                .person_month(&self.w.hr(), self.w.people[0], text)
                .await;
            let days = read.unwrap().days.into_iter();
            found.extend(
                days.filter(|d| (from..=to).contains(&d.date))
                    .filter(|d| d.plan.kind == DayKind::Work || d.plan.holiday_work)
                    .map(|d| d.date),
            );
            month = last_of(month) + Duration::days(1);
        }
        found
    }

    pub(super) async fn record(&self, who: Uuid, days: &[Date], value: &str) {
        self.record_over(None, who, days, value).await;
    }

    /// Records `days` in place of `base_entry_id`, a record that was voided.
    pub(super) async fn record_over(
        &self,
        base_entry_id: Option<Uuid>,
        who: Uuid,
        days: &[Date],
        value: &str,
    ) {
        let cells = days.iter().map(|&work_date| CellInput {
            employee_id: who,
            work_date,
            value: value.into(),
            long_span_confirmed: false,
            base_entry_id,
            hours: None,
            approves_minutes: 0,
            clocked_at: None,
        });
        let input = SaveInput {
            cells: cells.collect(),
            source: EntrySource::Manual,
            evidence: paper(),
        };
        let saved = self
            .w
            .store
            .save_entries(&self.w.hr(), &attendance::key(), input)
            .await;
        assert_eq!(usize::try_from(saved.unwrap().0.saved).unwrap(), days.len());
    }

    pub(super) async fn close_month(&self, month: Date) {
        let close = CloseMonth {
            month: month.to_string()[..7].into(),
            branch_scope: None,
            attest: true,
        };
        self.w.store.close_month(&self.w.hr(), close).await.unwrap();
    }

    /// Closes the next three months before they begin. The third person is on leave for the
    /// first; attendance takes no record for a day that has not come, so nobody else has one.
    pub(super) async fn close_early(&self) {
        attendance::seed(&self.pool, format!(
            "INSERT INTO leave_requests (org_id,branch_id,requester_user_id,subject_employee_id,leave_type,days,start_date,end_date,status,decided_by,decided_at,charge_state,charge_review_reasons,charge_units) \
             VALUES ('{}','{}',gen_random_uuid(),'{}','annual',1,'{}','{}','approved','{}',statement_timestamp(),'legacy_unverified',ARRAY[]::TEXT[],1)",
            self.w.org, self.w.branches[1], self.w.people[2], month_from_now(1), last_of(month_from_now(1)), self.w.admin
        )).await;
        for count in 1..=3 {
            self.close_month(month_from_now(count)).await;
        }
    }
}
