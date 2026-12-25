// SPDX-License-Identifier: LicenseRef-Proprietary
//! An exit date beside a blank exit column: nobody leaves by it until a person says so.
use super::{World, person, row};
use crate::import::exit_alone::{LoneExit, settle};
use crate::import::exit_day::ExitDay::{self, DayAfter, LastDay};
use crate::import::plan::{Decisions, ImportRow, PlannedRow};
use crate::import::review::{ReviewItem, review_queue};

const INSURANCE: &str = "Insurance ended";
const CONTRACT: &str = "end_date";

fn lone(label: &str, date: &str, day: Option<ExitDay>) -> LoneExit {
    LoneExit {
        label: label.into(),
        date: date.into(),
        day,
        stays: false,
    }
}

/// A row whose date stands under each of `labels` alone.
fn waiting(key: &str, number: &str, dates: &[LoneExit]) -> ImportRow {
    ImportRow {
        exit_alone: dates.to_vec(),
        ..row(key, Some(number), &format!("Person {number}"))
    }
}

fn headings(answers: &[(&str, Option<ExitDay>)]) -> Decisions {
    let exit_map = answers.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect();
    Decisions {
        exit_map,
        ..Decisions::default()
    }
}

/// The rows as the run reads them with `decisions`, planned, and what the queue asks.
fn planned(rows: &[ImportRow], decisions: &Decisions) -> (Vec<PlannedRow>, Vec<ReviewItem>) {
    let mut rows = rows.to_vec();
    for row in &mut rows {
        settle(row, decisions);
    }
    let plans = World::new(vec![person("E-1", "Person E-1", "ACTIVE")]).plan(&rows, decisions);
    let queue = review_queue(&rows, &plans, &[], &|_, _| None);
    (plans, queue.items)
}

/// `(status, exit date)` of a new person.
fn new_person(plan: &PlannedRow) -> (&str, Option<&str>) {
    let person = plan.new_person.as_ref().unwrap_or_else(|| {
        panic!("{:?} {:?}", plan.outcome, plan.refusal_code);
    });
    (person.status, person.exit_date.as_deref())
}

/// `(route, heading, date)` of the dates a row did not take over.
fn unused(plan: &PlannedRow) -> Vec<(&str, Option<&str>, Option<&str>)> {
    (plan.deferred.iter())
        .filter(|held| held.field == "exit_date")
        .map(|held| (held.route, held.from.as_deref(), held.to.as_deref()))
        .collect()
}

#[test]
fn a_lone_exit_date_holds_its_row_until_its_heading_is_answered() {
    let date = |text| [lone(INSURANCE, text, None)];
    let rows = [
        waiting("new", "E-9", &date("2026. 3. 31.")),
        waiting("on file", "E-1", &date("2026-03-31")),
        row("blank", Some("E-8"), "Person E-8"),
    ];
    let (held, asked) = planned(&rows, &Decisions::default());
    let outcomes: Vec<_> = held.iter().map(|p| (p.outcome, p.refusal_code)).collect();
    let refused = ("refused", Some("exit_unconfirmed"));
    assert_eq!(outcomes, [refused, refused, ("insert", None)]);
    let questions: Vec<_> = (asked.iter())
        .filter(|item| item.field == Some("exit_date"))
        .map(|item| {
            let answer = item.resolution.as_ref().unwrap();
            assert_eq!(answer.decision, "exit_map");
            assert_eq!(answer.choices, ["last_day", "day_after"]);
            assert!(item.blocking);
            let shown = (item.source_column.as_deref(), item.value.as_deref());
            (item.reason, answer.key.as_str(), shown)
        })
        .collect();
    let question = (INSURANCE, (Some(INSURANCE), Some("2026-03-31")));
    let question = ("exit_unconfirmed", question.0, question.1);
    assert_eq!(questions, [question; 2]);

    for (day, last) in [(LastDay, "2026-03-31"), (DayAfter, "2026-03-30")] {
        let (left, asked) = planned(&rows, &headings(&[(INSURANCE, Some(day))]));
        assert_eq!(new_person(&left[0]), ("EXITED", Some(last)));
        // Somebody on file leaves by their own exit case, as with any other exit date.
        assert_eq!(unused(&left[1]), [("exit_case", None, Some(last))]);
        // The answer stays open to change and holds nothing.
        let still = |item: &&ReviewItem| item.reason == "exit_answered" && !item.blocking;
        assert_eq!(asked.iter().filter(still).count(), 2);
    }

    let (stays, _) = planned(&rows, &headings(&[(INSURANCE, None)]));
    assert_eq!(new_person(&stays[0]), ("ACTIVE", None));
    for plan in &stays[..2] {
        assert_eq!(
            unused(plan),
            [("not_exit", Some(INSURANCE), Some("2026-03-31"))]
        );
    }
    assert!(unused(&stays[2]).is_empty());
}

#[test]
fn one_row_can_differ_from_its_heading() {
    let date = |key, number| {
        waiting(
            key,
            number,
            &[lone(INSURANCE, "2026-03-31", Some(DayAfter))],
        )
    };
    let rows = [date("a", "E-7"), date("b", "E-8")];
    let mut decisions = headings(&[(INSURANCE, None)]);
    decisions.exit_rows.insert("b".into(), Some(DayAfter));
    let (plans, asked) = planned(&rows, &decisions);
    assert_eq!(new_person(&plans[0]), ("ACTIVE", None));
    assert_eq!(new_person(&plans[1]), ("EXITED", Some("2026-03-30")));
    // The mapping said which day the column holds: only whether they left is asked.
    let choices = |item: &ReviewItem| item.resolution.as_ref().unwrap().choices.clone();
    assert!(
        asked
            .iter()
            .filter(|item| item.reason == "exit_answered")
            .all(|item| choices(item) == ["day_after"])
    );
    // The row's own answer is enough; the other one waits.
    decisions.exit_map.clear();
    let (plans, _) = planned(&rows, &decisions);
    assert_eq!(plans[0].refusal_code, Some("exit_unconfirmed"));
    assert_eq!(new_person(&plans[1]), ("EXITED", Some("2026-03-30")));
    // A date typed for the row goes before every answer.
    let typed = [("exit_date".to_owned(), "2026-02-28".to_owned())].into();
    decisions.cells.insert("b".into(), typed);
    let (plans, _) = planned(&rows, &decisions);
    assert_eq!(new_person(&plans[1]), ("EXITED", Some("2026-02-28")));
}

/// Two dates beside a third, blank exit column: each heading is asked about, the ones that mean
/// an exit decide it, and two of those that disagree are asked about as in any other row.
#[test]
fn each_heading_of_a_row_is_answered() {
    let rows = [waiting(
        "a",
        "E-7",
        &[
            lone(INSURANCE, "2026-03-31", None),
            lone(CONTRACT, "2026-12-31", None),
        ],
    )];
    let one = |answers: &[(&str, Option<ExitDay>)]| planned(&rows, &headings(answers));
    let (plans, asked) = one(&[(INSURANCE, Some(LastDay))]);
    assert_eq!(plans[0].refusal_code, Some("exit_unconfirmed"));
    let ids: std::collections::BTreeSet<_> = asked.iter().map(|item| &item.id).collect();
    assert_eq!(ids.len(), asked.len());
    let no_exit = |heading, date| ("not_exit", Some(heading), Some(date));
    let contract = no_exit(CONTRACT, "2026-12-31");
    // Somebody who left has the date that is no exit listed too.
    let (plans, _) = one(&[(INSURANCE, Some(LastDay)), (CONTRACT, None)]);
    assert_eq!(new_person(&plans[0]), ("EXITED", Some("2026-03-31")));
    assert_eq!(unused(&plans[0]), [contract]);
    let (plans, _) = one(&[(INSURANCE, None), (CONTRACT, None)]);
    let insurance = no_exit(INSURANCE, "2026-03-31");
    assert_eq!(unused(&plans[0]), [insurance, contract]);
    let (plans, asked) = one(&[(INSURANCE, Some(LastDay)), (CONTRACT, Some(LastDay))]);
    assert_eq!(plans[0].refusal_code, Some("exit_dates_differ"));
    let differ = asked.iter().find(|item| item.reason == "exit_dates_differ");
    let both = "2026-03-31, 2026-12-31";
    assert_eq!(differ.unwrap().value.as_deref(), Some(both));
}
