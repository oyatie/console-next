// SPDX-License-Identifier: LicenseRef-Proprietary
//! What somebody wrote as a bank, against the bundled list. A name that several institutions carry is
//! answered with all of them, for the person to choose; nothing here picks one or changes an account.
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use crate::Code;

#[derive(Deserialize)]
struct File<'a> {
    #[serde(borrow)]
    codes: Vec<Entry<'a>>,
}

#[derive(Deserialize)]
struct Entry<'a> {
    code: &'a str,
    label: &'a str,
    #[serde(borrow, default)]
    aliases: Vec<&'a str>,
    #[serde(borrow, default)]
    former: Vec<&'a str>,
    #[serde(borrow, default)]
    other_codes: Vec<&'a str>,
    #[serde(borrow, default)]
    ends_with: Vec<&'a str>,
}

/// The web's `findBanks` runs the file's examples too, so both answer alike.
const FILE: &str = include_str!("../data/bank-2026-12-28.json");

pub(crate) static CODES: LazyLock<Vec<Code>> = LazyLock::new(|| {
    // Bundled with the program: the tests count its entries, so an unreadable file never ships.
    serde_json::from_str::<File>(FILE)
        .map(|file| file.codes)
        .unwrap_or_default()
        .into_iter()
        .map(|entry| Code {
            code: entry.code,
            label: entry.label,
            aliases: Some(entry.aliases),
            former: Some(entry.former),
            other_codes: Some(entry.other_codes),
            ends_with: Some(entry.ends_with),
            ..Code::default()
        })
        .collect()
});

/// Letters and digits only, in lower case.
fn key(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The institutions that carry the name, else those whose members' names end like it: many legal
/// entities share one code, each under its own name.
fn meant(text: &str, named: impl Fn(&Code, &str) -> bool) -> Vec<&'static Code> {
    let wanted = key(text);
    if wanted.is_empty() {
        return Vec::new();
    }
    let by_name: Vec<_> = CODES.iter().filter(|c| named(c, &wanted)).collect();
    if !by_name.is_empty() {
        return by_name;
    }
    CODES
        .iter()
        .filter(|c| {
            c.ends_with
                .iter()
                .flatten()
                .any(|end| wanted.ends_with(end))
        })
        .collect()
}

/// Whether the institution goes by the name today.
fn is_called(bank: &Code, wanted: &str) -> bool {
    std::iter::once(&bank.label)
        .chain(bank.aliases.iter().flatten())
        .any(|name| key(name) == wanted)
}

/// Every institution `text` may mean: none when it is not known, more than one when the person has
/// to choose. The name of a bank that was merged away finds none, as its accounts may have moved.
#[must_use]
pub fn find(text: &str) -> Vec<&'static Code> {
    meant(text, is_called)
}

/// Why a stored account needs a look before money is sent to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Doubt {
    /// The name is another bank's than the code.
    NameDiffers,
    /// The code is not on the list.
    UnknownCode,
}

/// What is doubtful about a stored bank `code` and `name`; `None` when they fit together, and for a
/// name the list does not know, which says nothing against the code.
#[must_use]
pub fn check(code: &str, name: &str) -> Option<Doubt> {
    if !CODES.iter().any(|c| c.code == code) {
        return Some(Doubt::UnknownCode);
    }
    let banks = meant(name, |bank, wanted| {
        is_called(bank, wanted) || bank.former.iter().flatten().any(|n| key(n) == wanted)
    });
    (!banks.is_empty() && banks.iter().all(|c| c.code != code)).then_some(Doubt::NameDiffers)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use serde_json::Value;

    use super::*;

    fn examples(of: &str) -> Vec<Value> {
        let file: Value = serde_json::from_str(FILE).unwrap();
        file["examples"][of].as_array().unwrap().clone()
    }

    #[test]
    fn what_people_write_finds_the_bank_or_asks() {
        let names = examples("names");
        assert!(names.len() > 20);
        for example in names {
            let text = example["text"].as_str().unwrap();
            let found: Vec<_> = find(text).iter().map(|c| c.code).collect();
            assert_eq!(serde_json::json!(found), example["codes"], "{text}");
        }
    }

    #[test]
    fn a_stored_account_is_doubted_only_when_its_name_and_code_disagree() {
        for example in examples("stored") {
            let (code, name) = (example["code"].as_str(), example["name"].as_str());
            let doubt = check(code.unwrap(), name.unwrap());
            assert_eq!(serde_json::json!(doubt), example["doubt"], "{example}");
        }
    }

    /// A name two institutions carry sends money to the wrong one if either is taken for it: a new
    /// shared name has to be meant.
    #[test]
    fn only_these_institutions_share_a_name() {
        let mut names = BTreeMap::<String, BTreeSet<&str>>::new();
        let mut codes = BTreeSet::new();
        for bank in CODES.iter() {
            assert!(bank.code.len() == 3 && bank.code.bytes().all(|b| b.is_ascii_digit()));
            assert!(codes.insert(bank.code), "{} twice", bank.code);
            for name in std::iter::once(&bank.label).chain(bank.aliases.iter().flatten()) {
                assert_eq!(check(bank.code, name), None, "{name}");
                names.entry(key(name)).or_default().insert(bank.code);
            }
        }
        assert_eq!(codes.len(), 81);
        // A code given to one bank and offered for another would send money to the wrong one.
        for other in CODES.iter().flat_map(|c| c.other_codes.iter().flatten()) {
            assert!(codes.insert(other), "{other} is taken");
        }
        let shared: BTreeSet<Vec<&str>> = names
            .into_values()
            .filter(|codes| codes.len() > 1)
            .map(|codes| codes.into_iter().collect())
            .collect();
        assert_eq!(
            shared,
            BTreeSet::from([
                vec!["007", "030"],
                vec!["011", "012"],
                vec!["090", "288"],
                vec!["092", "271"],
                vec!["230", "238"],
                vec!["247", "289"],
                vec!["247", "294"],
            ])
        );
    }
}
