// SPDX-License-Identifier: LicenseRef-Proprietary
//! The Korean words of the entry grammar, read from `data/entry-words.json`: input syntax,
//! not copy. The web grammar reads the same file, so both take the same words.

use std::sync::LazyLock;

use serde::Deserialize;

/// Each list holds the words of one reading; every list has at least one word.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Words {
    pub as_scheduled: Vec<String>,
    /// Whole-cell activity tags; `activity_prefix` refuses a value that starts with one.
    pub activity: Vec<String>,
    pub activity_prefix: Vec<String>,
    pub absent: Vec<String>,
    pub outside_work: Vec<String>,
    pub business_trip: Vec<String>,
    pub day_off: Vec<String>,
    pub shift: Vec<String>,
    pub leave: Vec<String>,
    pub code_ambiguous: Vec<String>,
    pub status: Vec<String>,
    pub am: Vec<String>,
    pub pm: Vec<String>,
    /// After a lone hour: 9 o'clock.
    pub hour_mark: Vec<String>,
    /// Before the time away at the end of times (9-18, the mark, 1).
    pub break_mark: Vec<String>,
    pub overtime: Vec<String>,
    /// Longest first: holiday work, then holiday.
    pub holiday: Vec<String>,
    pub night: Vec<String>,
    pub hours: Vec<String>,
    pub minutes: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(rename = "about")]
    _about: String,
    words: Words,
}

pub(crate) const SOURCE: &str = include_str!("../../data/entry-words.json");

static WORDS: LazyLock<Words> = LazyLock::new(|| {
    // A corrupt built-in word list must fail closed; the tests below read this embedded data.
    #[expect(clippy::expect_used)]
    serde_json::from_str::<File>(SOURCE)
        .expect("embedded entry words must match their typed schema")
        .words
});

pub(crate) fn words() -> &'static Words {
    &WORDS
}

/// `v` is one of `list`.
pub(crate) fn is(list: &[String], v: &str) -> bool {
    list.iter().any(|w| w == v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_reading_has_words_and_no_word_is_blank() {
        let w = words();
        for list in [
            &w.as_scheduled,
            &w.activity,
            &w.activity_prefix,
            &w.absent,
            &w.outside_work,
            &w.business_trip,
            &w.day_off,
            &w.shift,
            &w.leave,
            &w.code_ambiguous,
            &w.status,
            &w.am,
            &w.pm,
            &w.hour_mark,
            &w.break_mark,
            &w.overtime,
            &w.holiday,
            &w.night,
            &w.hours,
            &w.minutes,
        ] {
            assert!(!list.is_empty());
            assert!(list.iter().all(|w| !w.trim().is_empty() && w.trim() == w));
        }
        assert!(w.holiday.windows(2).all(|p| p[0].len() >= p[1].len()));
    }

    #[test]
    fn the_draft_grammar_imports_this_same_word_list() {
        let web =
            include_str!("../../../../../../apps/web/src/features/attendance/domain/grammar.ts");
        assert!(web.contains(
            r#"from "../../../../../../backend/crates/attendance/domain/data/entry-words.json";"#
        ));
    }
}
