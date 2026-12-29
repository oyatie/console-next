// SPDX-License-Identifier: LicenseRef-Proprietary
//! The birth date of a file that has registration numbers and no birth dates.
use time::Date;
use time::macros::date;

use super::{World, person, row};
use crate::import::plan::{Decisions, ImportRow};
use crate::import::review::review_queue;

const IN_NUMBER: Date = date!(1962 - 03 - 04);

fn numbered(key: &str, number: &str, name: &str, birth: Option<&str>) -> ImportRow {
    ImportRow {
        birth_date: birth.map(Into::into),
        number_birth_date: Some(IN_NUMBER),
        ..row(key, Some(number), name)
    }
}

#[test]
fn the_number_gives_the_birth_date_the_file_leaves_out() {
    let mut dated = person("E-3", "Lee Three", "ACTIVE");
    dated.birth_date = Some(date!(1962 - 03 - 05));
    let world = World::new(vec![person("E-2", "Park Two", "ACTIVE"), dated]);
    let mut unborn = numbered("f|r5", "E-5", "Han Five", None);
    unborn.number_birth_date = Some(date!(2026 - 10 - 06));
    let rows = [
        numbered("f|r1", "E-1", "Kim One", None),
        numbered("f|r2", "E-2", "Park Two", None),
        // Nobody on file is refused or changed because the number says another day.
        numbered("f|r3", "E-3", "Lee Three", None),
        numbered("f|r4", "E-4", "Choi Four", Some("1962-04-03")),
        unborn,
    ];
    let plan = world.plan(&rows, &Decisions::default());
    let born = |at: usize| plan[at].new_person.as_ref().unwrap().birth_date.clone();
    assert_eq!(born(0).as_deref(), Some("1962-03-04"));
    let filled: Vec<_> = (plan[1].diff.iter())
        .map(|change| (change.field, change.from.as_deref(), change.to.as_str()))
        .collect();
    assert_eq!(filled, [("birth_date", None, "1962-03-04")]);
    assert_eq!((plan[2].outcome, plan[2].diff.len()), ("unchanged", 0));
    assert_eq!(born(3).as_deref(), Some("1962-04-03"));
    assert_eq!(born(4), None);

    let queue = review_queue(&rows, &plan, &[], &|_, _| None);
    let named: Vec<_> = (queue.items.iter())
        .filter(|item| item.reason == "birth_date_mismatch")
        .map(|item| (item.row, item.blocking, item.field))
        .collect();
    assert_eq!(named, [(Some(2), false, Some("birth_date"))]);
    assert_eq!(queue.blocking, 0);
}

#[test]
fn another_birthday_holds_nobody_whose_number_is_the_same() {
    let known = |number: &str, name: &str, hash: Option<&[u8]>| {
        let mut known = person(number, name, "ACTIVE");
        known.birth_date = Some(IN_NUMBER);
        known.rrn_hmac_v2 = hash.map(Into::into);
        known
    };
    let world = World::new(vec![
        known("E-1", "Kim One", Some(b"rrn:f|r1")),
        known("E-2", "Park Two", Some(b"rrn:other")),
        known("E-3", "Lee Three", None),
    ]);
    let lunar = Some("1962-01-28");
    let rows = [
        numbered("f|r1", "E-1", "Kim One", lunar),
        numbered("f|r2", "E-2", "Park Two", lunar),
        numbered("f|r3", "E-3", "Lee Three", lunar),
    ];
    let plan = world.plan(&rows, &Decisions::default());
    assert_eq!((plan[0].outcome, plan[0].diff.len()), ("unchanged", 0));
    let kept: Vec<_> = (plan[0].deferred.iter())
        .map(|d| (d.field, d.from.as_deref(), d.to.as_deref(), d.route))
        .collect();
    assert_eq!(
        kept,
        [("birth_date", Some("1962-03-04"), lunar, "correction")]
    );
    for refused in &plan[1..] {
        assert_eq!(refused.refusal_code, Some("identity_mismatch"));
        assert_eq!(refused.refusal_field, Some("birth_date"));
    }

    let queue = review_queue(&rows[..1], &plan[..1], &[], &|_, _| None);
    let named: Vec<_> = (queue.items.iter())
        .map(|item| (item.reason, item.blocking, item.field))
        .collect();
    assert_eq!(named, [("deferred_change", false, Some("birth_date"))]);
}
