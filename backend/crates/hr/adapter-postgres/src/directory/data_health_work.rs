// SPDX-License-Identifier: LicenseRef-Proprietary
//! Which step each missing detail blocks and when that step is due, folded from one row per person.
//! A date is only ever carried here from the filing register, a payroll or a contract.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::Serialize;
use time::Date;
use uuid::Uuid;

use super::data_health_types::{
    DataHealthPerson, DataHealthPlaceCount, DataHealthStepCount, DataHealthWork, DataHealthWorkRow,
};
use super::next_payday::NextPayday;
use crate::statutory::AcquisitionDue;

/// The people one row lists; the count beside them is of everyone.
pub(super) const MAX_PEOPLE: usize = 50;
/// The soonest dated rows served; `dated_rows` counts them all.
const MAX_DATED_ROWS: usize = 100;

/// Fields the worker register must hold.
const REGISTER: [&str; 7] = [
    "birth",
    "job",
    "hire",
    "contractEnd",
    "sex",
    "address",
    "career",
];
/// Details an acquisition report cannot be made without.
const ENROLMENT: [&str; 5] = [
    "rrn_missing",
    "unplaced",
    "nationality_missing",
    "residence_missing",
    "employment_type_missing",
];
/// Details everybody has once their record is whole, so a clean one is worth saying.
const EVERYONE: [&str; 14] = [
    "employment_type_missing",
    "hire",
    "unplaced",
    "department_missing",
    "rrn_missing",
    "bank_account_missing",
    "birth",
    "sex",
    "address",
    "job",
    "career",
    "contractEnd",
    "identity_review",
    "failed_action",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Step {
    Enrolment,
    AttendanceCutoff,
    Payday,
    ContractEnd,
    /// The worker register, which has no day of its own.
    Register,
    /// A detail of the record that no coming step waits for.
    Record,
}

/// One person with something missing, as the directory shows them to this reader.
pub(super) struct PersonGaps {
    pub employee_id: Uuid,
    pub employee_number: Option<String>,
    pub name: String,
    pub status: String,
    pub legal_entity_id: Option<Uuid>,
    pub workplace_id: Option<Uuid>,
    pub register_gap: bool,
    pub categories: Vec<String>,
    /// Details only a step asks for, beside the categories.
    pub step_fields: Vec<String>,
    /// The last day of a contract that ends within the company's notice.
    pub contract_ends_on: Option<Date>,
}

impl PersonGaps {
    pub(super) fn is_at(&self, legal_entity: Option<Uuid>, workplace: Option<Uuid>) -> bool {
        legal_entity.is_none_or(|id| self.legal_entity_id == Some(id))
            && workplace.is_none_or(|id| self.workplace_id == Some(id))
    }

    fn fields(&self) -> impl Iterator<Item = &str> {
        self.categories
            .iter()
            .chain(&self.step_fields)
            .map(String::as_str)
            .chain(self.contract_ends_on.map(|_| "contract_ending"))
    }
}

/// Where the dates come from.
pub(super) struct Steps {
    pub today: Date,
    pub enrolments: HashMap<Uuid, AcquisitionDue>,
    pub paydays: HashMap<Uuid, NextPayday>,
}

/// What makes two people one row; it sorts dated work first, soonest first.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Need<'a> {
    undated: bool,
    due_on: Option<Date>,
    step: Step,
    field: &'a str,
    insurer: Option<&'a str>,
    pay_group: Option<&'a str>,
    pay_month: Option<Date>,
}

impl<'a> Need<'a> {
    fn on(due_on: Option<Date>, step: Step, field: &'a str) -> Self {
        Self {
            undated: due_on.is_none(),
            due_on,
            step,
            field,
            insurer: None,
            pay_group: None,
            pay_month: None,
        }
    }

    fn pay(payday: &'a NextPayday, on: Date, step: Step, field: &'a str) -> Self {
        Self {
            pay_group: Some(&payday.pay_group),
            pay_month: Some(payday.month),
            ..Self::on(Some(on), step, field)
        }
    }
}

impl Steps {
    /// The step `field` blocks for this person; `None` when nothing coming asks for it.
    fn need<'a>(&'a self, person: &'a PersonGaps, field: &'a str) -> Option<Need<'a>> {
        let payday = self.paydays.get(&person.employee_id);
        Some(match field {
            _ if REGISTER.contains(&field) => Need::on(None, Step::Register, field),
            "contract_ending" => Need::on(person.contract_ends_on, Step::ContractEnd, field),
            "contract_wage_missing" => {
                let payday = payday.filter(|payday| !payday.has_wage)?;
                // The figures close at the cutoff; once that has passed, the payment still waits.
                match payday.cutoff_on.filter(|on| *on >= self.today) {
                    Some(on) => Need::pay(payday, on, Step::AttendanceCutoff, field),
                    None => Need::pay(payday, payday.pay_on, Step::Payday, field),
                }
            }
            "bank_account_missing" if let Some(payday) = payday => {
                Need::pay(payday, payday.pay_on, Step::Payday, field)
            }
            _ if ENROLMENT.contains(&field)
                && let Some(due) = self.enrolments.get(&person.employee_id) =>
            {
                Need {
                    insurer: Some(&due.insurer),
                    ..Need::on(Some(due.on), Step::Enrolment, field)
                }
            }
            _ => Need::on(None, Step::Record, field),
        })
    }

    /// The rows and counts of everyone at the chosen place; `places` counts dated work everywhere,
    /// so choosing one place does not empty the others.
    pub(super) fn work(
        &self,
        people: &[PersonGaps],
        legal_entity: Option<Uuid>,
        workplace: Option<Uuid>,
    ) -> DataHealthWork {
        let mut rows = BTreeMap::<Need<'_>, Vec<&PersonGaps>>::new();
        let mut steps = BTreeMap::<Step, i64>::new();
        let mut places = BTreeMap::<(Option<Uuid>, Option<Uuid>), i64>::new();
        let mut missing = BTreeSet::<&str>::new();
        let (mut overdue, mut within_seven_days, mut dated, mut undated) = (0, 0, 0, 0);
        for person in people {
            let needs: Vec<Need<'_>> = person
                .fields()
                .filter_map(|field| self.need(person, field))
                .collect();
            let first_due = needs.iter().filter_map(|need| need.due_on).min();
            if first_due.is_some() {
                *places
                    .entry((person.legal_entity_id, person.workplace_id))
                    .or_default() += 1;
            }
            if !person.is_at(legal_entity, workplace) {
                continue;
            }
            missing.extend(person.fields());
            if let Some(on) = first_due {
                dated += 1;
                match (on - self.today).whole_days() {
                    ..0 => overdue += 1,
                    0..=7 => within_seven_days += 1,
                    _ => {}
                }
            }
            undated += i64::from(needs.iter().any(|need| need.undated));
            for step in needs.iter().map(|need| need.step).collect::<BTreeSet<_>>() {
                *steps.entry(step).or_default() += 1;
            }
            for need in needs {
                rows.entry(need).or_default().push(person);
            }
        }
        let (due, mut open): (Vec<_>, Vec<_>) = rows
            .into_iter()
            .map(|(need, people)| self.row(&need, &people))
            .partition(|row| row.due_on.is_some());
        open.sort_by_key(|row| (row.step, -row.people_count));
        DataHealthWork {
            overdue,
            within_seven_days,
            dated,
            dated_rows: due.len(),
            undated,
            rows: due.into_iter().take(MAX_DATED_ROWS).chain(open).collect(),
            steps: steps
                .into_iter()
                .map(|(step, people)| DataHealthStepCount { step, people })
                .collect(),
            places: places
                .into_iter()
                .map(
                    |((legal_entity_id, workplace_id), people)| DataHealthPlaceCount {
                        legal_entity_id,
                        workplace_id,
                        people,
                    },
                )
                .collect(),
            complete: EVERYONE
                .into_iter()
                .filter(|field| !missing.contains(field))
                .collect(),
        }
    }

    fn row(&self, need: &Need<'_>, people: &[&PersonGaps]) -> DataHealthWorkRow {
        let first = people[0];
        DataHealthWorkRow {
            step: need.step,
            field: need.field.to_owned(),
            due_on: need.due_on.map(|on| on.to_string()),
            due_in_days: need.due_on.map(|on| (on - self.today).whole_days()),
            statutory: matches!(need.step, Step::Enrolment | Step::Register),
            insurer: need.insurer.map(str::to_owned),
            pay_group: need.pay_group.map(str::to_owned),
            pay_month: need.pay_month.map(|on| on.to_string()[..7].to_owned()),
            people_count: i64::try_from(people.len()).unwrap_or(i64::MAX),
            first: DataHealthPerson {
                employee_id: first.employee_id,
                employee_number: first.employee_number.clone(),
                name: first.name.clone(),
            },
            employee_ids: people
                .iter()
                .take(MAX_PEOPLE)
                .map(|person| person.employee_id)
                .collect(),
        }
    }
}
