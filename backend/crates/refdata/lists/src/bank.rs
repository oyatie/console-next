// SPDX-License-Identifier: LicenseRef-Proprietary
//! What somebody wrote as a bank, against the bundled list. A name that several institutions carry is
//! answered with all of them, for the person to choose; nothing here picks one or changes an account.
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use crate::Code;

#[derive(Deserialize)]
struct File {
    #[serde(borrow)]
    codes: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    code: &'static str,
    label: &'static str,
    #[serde(borrow, default)]
    aliases: Vec<&'static str>,
    #[serde(borrow)]
    ends_with: Option<&'static str>,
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
            ends_with: entry.ends_with,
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

/// Every institution `text` may mean: none when it is not known, more than one when the person has
/// to choose.
#[must_use]
pub fn find(text: &str) -> Vec<&'static Code> {
    let wanted = key(text);
    if wanted.is_empty() {
        return Vec::new();
    }
    let named: Vec<_> = CODES
        .iter()
        .filter(|c| {
            std::iter::once(&c.label)
                .chain(c.aliases.iter().flatten())
                .any(|name| key(name) == wanted)
        })
        .collect();
    if !named.is_empty() {
        return named;
    }
    // Many legal entities share one code, each under its own name.
    CODES
        .iter()
        .filter(|c| c.ends_with.is_some_and(|end| wanted.ends_with(end)))
        .collect()
}

/// Why a stored account needs a look before money is sent to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Doubt {
    /// The code is on the list, under another name.
    NameDiffers,
    /// The code is not on the list.
    UnknownCode,
}

/// What is doubtful about a stored bank `code` and `name`; `None` when they fit together.
#[must_use]
pub fn check(code: &str, name: &str) -> Option<Doubt> {
    if !CODES.iter().any(|c| c.code == code) {
        return Some(Doubt::UnknownCode);
    }
    let fits = find(name).iter().any(|c| c.code == code);
    (!fits).then_some(Doubt::NameDiffers)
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
        assert_eq!(codes.len(), 53);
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
            ])
        );
    }
}
