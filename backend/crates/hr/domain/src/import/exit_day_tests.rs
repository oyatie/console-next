// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::panic)]
use super::*;
use crate::import::detect::tests::sheet;
use crate::import::detect::{SheetDetection, detect};

#[test]
fn a_day_after_is_read_as_the_day_before_it() {
    let read = |day: ExitDay, text: &str| day.last_day(text.to_owned());
    for written in ["2026-03-01", "2026. 3. 1.", "20260301", "46082"] {
        assert_eq!(read(ExitDay::DayAfter, written), "2026-02-28", "{written}");
        assert_eq!(read(ExitDay::LastDay, written), written);
    }
    for unread in ["26.03.01", "soon"] {
        assert_eq!(read(ExitDay::DayAfter, unread), unread);
    }
    for day in [ExitDay::LastDay, ExitDay::DayAfter] {
        assert_eq!(ExitDay::from_code(day.code()), Some(day));
        assert_eq!(serde_json::to_value(day).unwrap(), day.code());
    }
}

/// Only the form's own words say the day. Its earlier words, the field's key and a client's words
/// do not.
#[test]
fn only_a_heading_that_says_the_last_working_day_is_not_asked_about() {
    let column = form_spec().columns.iter().find(|c| c.key == EXIT_DATE);
    let column = column.unwrap();
    for says in [&column.label.en, &column.label.ko] {
        assert!(says_last_day(says), "{says}");
    }
    let others = ["exit_date", "end_date", "Left on", ""];
    for open in (column.formerly.iter().map(String::as_str)).chain(others) {
        assert!(!says_last_day(open), "{open}");
    }
}

type Memory = BTreeMap<String, Option<String>>;

/// `Kim One`'s row under a last-working-day heading, an open one, and either's neighbour.
fn read(cells: &[(&str, &str)], given: &[(&str, ExitDay)], memory: &Memory) -> (ExitRead, bool) {
    let header: Vec<&str> = [
        &["name"],
        &cells.iter().map(|c| c.0).collect::<Vec<_>>()[..],
    ]
    .concat();
    let row: Vec<&str> = [
        &["Kim One"],
        &cells.iter().map(|c| c.1).collect::<Vec<_>>()[..],
    ]
    .concat();
    let sheet = sheet("Staff", &[&header, &row]);
    let SheetDetection::Mapped { columns, .. } = detect(&sheet, memory, None).unwrap() else {
        panic!("the header was not read");
    };
    let given = given
        .iter()
        .map(|(at, day)| ((*at).to_owned(), *day))
        .collect();
    let exits = ExitColumns::of(&columns, &given, |label| {
        ExitDay::from_code(memory.get(&exit_day_memory_key(label))?.as_deref()?)
    });
    let text = |column| Some(sheet.rows[1].text(column)).filter(|text| !text.is_empty());
    let day_open = |(exit, _): (&ExitColumn, String)| exit.day.is_none();
    let asked = exits.taken(text).is_some_and(day_open);
    (exits.read(text), asked)
}

fn memory(kept: &[(&str, Option<&str>)]) -> Memory {
    (kept.iter())
        .map(|(key, answer)| ((*key).to_owned(), answer.map(str::to_owned)))
        .collect()
}

/// The dates a row is asked about before they count, with their headings.
fn alone(read: &ExitRead) -> Vec<(&str, &str)> {
    (read.alone.iter())
        .map(|lone| (lone.label.as_str(), lone.date.as_str()))
        .collect()
}

/// Both headings or one, filled or empty, with nothing remembered, "left out" or an answer: no
/// date is lost, and one whose day nobody has said is asked about. Of two headings that both leave
/// the day open, the one that stands first is read as it was answered.
#[test]
fn the_exit_date_is_found_whichever_column_holds_it() {
    const SAYS: &str = "Last working day";
    const OPEN: &str = "termination date";
    let open_key = exit_day_memory_key(OPEN);
    let (says_key, open_label) = (memory_key(SAYS), memory_key(OPEN));
    // What is remembered, and what each row then reads: the date, or a question.
    let nothing = memory(&[]);
    // As saving a file with both headings once left the second out, whichever it was.
    let once_left_out = memory(&[(&says_key, None), (&open_label, Some(EXIT_DATE))]);
    let other_left_out = memory(&[(&says_key, Some(EXIT_DATE)), (&open_label, None)]);
    let after = memory(&[
        (&open_label, Some(EXIT_DATE)),
        (&open_key, Some("day_after")),
    ]);
    let last = memory(&[
        (&open_label, Some(EXIT_DATE)),
        (&open_key, Some("last_day")),
    ]);
    let neighbours = memory(&[("exit_day:leftcompanyon", Some("day_after"))]);
    let (says, open) = ("2026-02-28", "2026-03-01");
    let table: [(&[(&str, &str)], [Option<&str>; 6]); 8] = [
        // One heading: the day it says, or the day somebody said.
        (&[(SAYS, says)], [Some(says); 6]),
        (
            &[(OPEN, open)],
            [None, None, None, Some(says), Some(open), None],
        ),
        // Both, filled: the heading that says the last working day, whichever stands first.
        (&[(SAYS, says), (OPEN, open)], [Some(says); 6]),
        (&[(OPEN, open), (SAYS, says)], [Some(says); 6]),
        (&[(OPEN, says), (SAYS, says)], [Some(says); 6]),
        // The other heading blank: the one that says the last working day is enough.
        (&[(SAYS, says), (OPEN, "")], [Some(says); 6]),
        // Two that disagree by more than the one day are both named.
        (
            &[(OPEN, "2026-03-31"), (SAYS, says)],
            [Some("2026-02-28, 2026-03-31"); 6],
        ),
        (
            &[(OPEN, "2026-02-27"), (SAYS, says)],
            [Some("2026-02-28, 2026-02-27"); 6],
        ),
    ];
    let kept = [
        &nothing,
        &once_left_out,
        &other_left_out,
        &after,
        &last,
        &neighbours,
    ];
    for (cells, expected) in table {
        for (at, (memory, expected)) in kept.into_iter().zip(expected).enumerate() {
            let (read, asked) = read(cells, &[], memory);
            assert_eq!(asked, expected.is_none(), "{cells:?} {at}");
            if let Some(date) = expected {
                assert_eq!(read.date.as_deref(), Some(date), "{cells:?} {at}");
                assert_eq!(dates_differ(date), date.contains(','), "{date}");
            }
        }
        // The heading that says it blank, the other filled: held, whatever is remembered.
        for (memory, day) in kept.into_iter().zip([
            None,
            None,
            None,
            Some(ExitDay::DayAfter),
            Some(ExitDay::LastDay),
            None,
        ]) {
            for cells in [[(SAYS, ""), (OPEN, open)], [(OPEN, open), (SAYS, "")]] {
                let (read, asked) = read(&cells, &[], memory);
                assert_eq!((read.date.as_ref(), asked), (None, false), "{cells:?}");
                assert_eq!(alone(&read), [(OPEN, open)], "{cells:?}");
                assert_eq!(read.alone[0].day, day, "{cells:?}");
            }
        }
    }
}

/// Which heading names the exit is never guessed: with one of two or three blank, each filled one
/// is asked about, whichever stands first, and only a date counts as filled.
#[test]
fn a_date_beside_a_blank_exit_column_is_held() {
    let (left, end) = ("exit date", "end_date");
    let (day, other) = ("2026-03-01", "2026-12-31");
    let days = memory(&[
        (&exit_day_memory_key(left), Some("last_day")),
        (&exit_day_memory_key(end), Some("last_day")),
    ]);
    type Dates<'a> = &'a [(&'a str, &'a str)];
    let table: [(Dates, Dates); 9] = [
        (&[(left, ""), (end, day)], &[(end, day)]),
        (&[(end, day), (left, "")], &[(end, day)]),
        (&[(left, day), (end, "")], &[(left, day)]),
        (&[(left, "still here"), (end, day)], &[]),
        (&[(end, day), (left, "still here")], &[(end, day)]),
        (&[(left, ""), (end, "none")], &[]),
        (&[(left, ""), (end, "")], &[]),
        (&[(left, day), (end, day)], &[]),
        (
            &[(left, day), (end, other), ("termination date", "")],
            &[(left, day), (end, other)],
        ),
    ];
    for (cells, held) in table {
        for kept in [&memory(&[]), &days] {
            let (read, _) = read(cells, &[], kept);
            assert_eq!(alone(&read), held, "{cells:?}");
            assert!(held.is_empty() || read.date.is_none(), "{cells:?}");
        }
    }
}

/// An answer for this sheet goes before the remembered one, and only to the column it names.
#[test]
fn an_answer_belongs_to_its_column() {
    let kept = memory(&[(&exit_day_memory_key("exit date"), Some("last_day"))]);
    let cells = [("exit date", ""), ("termination date", "2026-03-01")];
    let day = |given: &[(&str, ExitDay)]| read(&cells, given, &kept).0.alone[0].day;
    assert_eq!(day(&[]), None);
    assert_eq!(day(&[("B", ExitDay::DayAfter)]), None);
    assert_eq!(day(&[("C", ExitDay::DayAfter)]), Some(ExitDay::DayAfter));
    let both = [("B", ExitDay::DayAfter), ("C", ExitDay::LastDay)];
    assert_eq!(day(&both), Some(ExitDay::LastDay));
}

/// A person's own "left out" stands: it is kept beside the heading's answer.
#[test]
fn a_heading_a_person_left_out_is_not_read() {
    let key = memory_key("exit date");
    let kept = memory(&[(&key, None), (&exit_day_memory_key("exit date"), None)]);
    let (read, _) = read(&[("exit date", "2026-03-01")], &[], &kept);
    assert_eq!(read, ExitRead::default());
}

/// A date typed over a person's cell is read as the column it corrects; over two dates that
/// disagree it is the last working day itself.
#[test]
fn a_correction_belongs_to_the_column_the_date_comes_from() {
    let kept = memory(&[(&exit_day_memory_key("exit date"), Some("day_after"))]);
    for (cells, column, day_after) in [
        ([("exit date", "soon"), ("Last working day", "")], 1, true),
        // Held for an answer: a date typed instead is the last working day.
        (
            [("exit date", "2026-03-01"), ("Last working day", "")],
            1,
            false,
        ),
        ([("exit date", ""), ("Last working day", "")], 2, false),
        (
            [("exit date", "2026-03-01"), ("Last working day", "soon")],
            2,
            false,
        ),
        (
            [
                ("exit date", "2026-03-31"),
                ("Last working day", "2026-02-28"),
            ],
            2,
            false,
        ),
    ] {
        let (read, _) = read(&cells, &[], &kept);
        assert_eq!(read.column, Some(column), "{cells:?}");
        assert_eq!(read.day_after.is_some(), day_after, "{cells:?}");
    }
    let (read, _) = read(&[("exit date", "")], &[], &kept);
    assert_eq!(
        (read.date, read.day_after.as_deref()),
        (None, Some("exit date"))
    );
}
