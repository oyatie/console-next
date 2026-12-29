// SPDX-License-Identifier: LicenseRef-Proprietary
//! Roster facts an import records on a person (nationality, residence status,
//! first hire date, annual-leave base date and settlement basis, work
//! arrangement, qualifications and the severance interim-settlement date): how
//! a cell reads into the stored form the correction path takes. A home address,
//! a personal email and a note are not import facts: their cells would sit in
//! clear in the append-only import staging, so they are entered on the record. A cell that cannot be read is held (left off and
//! named), never cut short and never a reason to refuse the row.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use super::cells::parse_import_date;
use super::pii::import_header_match_key;
use crate::personal::{
    normalize_coded, normalize_qualifications, normalize_residence_status, validate_first_hire,
    validate_residence_nationality,
};

/// The import targets that are roster facts; each is also its correction field.
pub const FACT_TARGETS: [&str; 8] = [
    "nationality",
    "residence_status",
    "first_hire_date",
    "leave_base_date",
    "leave_settlement_basis",
    "work_arrangement",
    "qualifications",
    "severance_interim_date",
];

/// Facts staged apart from the stored row, like a mobile phone: a home address, a personal
/// email and the note. Their headers are restricted to their own field, their cells never
/// reach the stored row, and the plan weighs them against the record and names them without
/// their values (`staged_facts`, `deferred`); the settle takes the values from the stage.
pub const STAGED_FACTS: [&str; 4] = [
    "address",
    "personal_email",
    "register_note",
    "emergency_contacts",
];

/// How the note shows in a rollback preview (the reveal masks the address and the
/// email): one constant, whatever the value.
pub const STAGED_MASK: &str = "\u{2022}\u{2022}\u{2022}";

/// The reference catalogs a fact cell is read against.
#[derive(Debug, Clone, Default)]
pub struct FactCatalogs {
    /// Match key (code, Korean or English name, search term) → ISO code.
    pub countries: BTreeMap<String, String>,
    /// Residence status codes in force.
    pub residence: BTreeSet<String>,
}

/// Lower case with spaces and punctuation removed, so `South Korea` and `southkorea` meet.
fn key(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The match keys of one catalog country.
#[must_use]
pub fn country_keys(code: &str, ko: &str, en: &str, terms: &str) -> Vec<(String, String)> {
    [code, ko, en]
        .into_iter()
        .chain(terms.split([',', ';']))
        .map(key)
        .filter(|k| !k.is_empty())
        .map(|k| (k, code.to_owned()))
        .collect()
}

/// The fact fields' own labels and the words a roster writes for the coded facts,
/// shared with the web's column mapper (`fieldLabels`, `factValueWords`).
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct FactRules {
    field_labels: BTreeMap<String, String>,
    fact_value_words: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    /// Sejong's province as an address may name it (no city, county or district).
    sejong_provinces: Vec<String>,
}

static RULES: LazyLock<FactRules> = LazyLock::new(|| {
    // A corrupt built-in rule file must fail closed; the tests below read it.
    #[expect(clippy::expect_used)]
    serde_json::from_str(include_str!(
        "../../../../../../packages/i18n/src/catalogs/import-restricted-headers.json"
    ))
    .expect("embedded import header rules must hold the fact labels and value words")
});

/// The fact target a header names when it is the field's own label (as the web reads it).
#[must_use]
pub fn label_target(header: &str) -> Option<&'static str> {
    let wanted = import_header_match_key(header);
    FACT_TARGETS.into_iter().find(|target| {
        RULES
            .field_labels
            .get(*target)
            .is_some_and(|label| import_header_match_key(label) == wanted)
    })
}

fn coded(target: &str, raw: &str) -> Option<String> {
    if let Some(code) = super::form::form_option_code(target, raw) {
        return Some(code.to_owned());
    }
    if let Ok(Some(code)) = normalize_coded(target, &raw.replace([' ', '-'], "_")) {
        return Some(code);
    }
    let text: String = raw.split_whitespace().collect();
    let words = RULES.fact_value_words.get(target)?;
    let mut hits = (words.iter())
        .filter(|(_, list)| list.iter().any(|word| text.contains(word.as_str())))
        .map(|(code, _)| code);
    let first = hits.next()?;
    // A cell naming two different kinds is not a reading.
    hits.next().is_none().then(|| first.clone())
}

/// One fact cell in stored form, or `None` when it cannot be read.
#[must_use]
pub fn read_fact(target: &str, raw: &str, catalogs: &FactCatalogs) -> Option<String> {
    let text = raw.trim();
    if text.is_empty() {
        return None;
    }
    match target {
        "nationality" => catalogs.countries.get(&key(text)).cloned(),
        "residence_status" => normalize_residence_status(text)
            .ok()
            .flatten()
            .filter(|code| catalogs.residence.contains(code)),
        "first_hire_date" | "leave_base_date" | "severance_interim_date" => {
            parse_import_date(text).map(|day| day.to_string())
        }
        "leave_settlement_basis" | "work_arrangement" => coded(target, text),
        "qualifications" => {
            let names = text
                .split(['\n', ',', ';', '/', '·'])
                .map(str::to_owned)
                .collect();
            let names = normalize_qualifications(names).ok()?;
            (!names.is_empty())
                .then(|| serde_json::to_string(&names).ok())
                .flatten()
        }
        _ => None,
    }
}

/// One staged fact cell in the form the record keeps, or `None` when it cannot be read: a
/// personal email as the record keeps it, a one-line address as the record form reads one
/// (the register's address check then runs where it lives), a note within its bound.
#[must_use]
pub fn read_staged(target: &str, raw: &str) -> Option<String> {
    let text = raw.trim();
    // A registration number is never kept as a note, an address or an email, nor a whole
    // number that may be one Excel stripped of its zeros.
    if text.is_empty()
        || super::rrn::is_rrn_value(text)
        || super::pii::may_be_stripped_zero_rrn(&super::rrn_value::number_text(text))
    {
        return None;
    }
    match target {
        "personal_email" => crate::profile::facts::normalize_email(text, target).ok(),
        "address" => manual_address(text),
        "register_note" => crate::register::normalize_register_note(text)
            .ok()
            .flatten(),
        "emergency_contacts" => emergency_contact(text),
        _ => None,
    }
}

/// One emergency contact typed as name/relation/phone (or name/phone), as the record keeps
/// one the employee has not confirmed. An unknown or missing relation word reads as OTHER.
fn emergency_contact(text: &str) -> Option<String> {
    const RELATIONS: [&str; 6] = ["SPOUSE", "PARENT", "CHILD", "SIBLING", "RELATIVE", "OTHER"];
    let parts: Vec<&str> = text.split('/').map(str::trim).collect();
    let (name, relation, phone) = match parts.as_slice() {
        [name, phone] => (*name, "", *phone),
        [name, relation, phone] => (*name, *relation, *phone),
        _ => return None,
    };
    let phone = super::roster_cells::import_phone(phone)?;
    let relation = (RELATIONS
        .iter()
        .find(|code| code.eq_ignore_ascii_case(relation)))
    .map(|code| (*code).to_owned())
    .or_else(|| coded("emergency_contact_relation", relation))
    .unwrap_or_else(|| "OTHER".into());
    (1..=50).contains(&name.chars().count()).then(|| {
        serde_json::json!([{"name": name, "relation": relation, "phone": phone, "contact_notified": false}])
            .to_string()
    })
}

/// A home address typed on one line, read as the record form reads one (an unverified
/// manual address): the province is the first word and the district the next one or two
/// words ending in si, gun or gu (in Hangul or romanized).
fn manual_address(text: &str) -> Option<String> {
    // A postal code written ahead of the address ("06236", "(06236)", "[135-080]") is not
    // its province.
    let zip = |word: &str| {
        let code = word.trim_matches(['(', ')', '[', ']']);
        let digits =
            |part: &str, n: usize| part.len() == n && part.bytes().all(|b| b.is_ascii_digit());
        digits(code, 5)
            || code
                .split_once('-')
                .is_some_and(|(a, b)| digits(a, 3) && digits(b, 3))
    };
    let words: Vec<&str> = text.split_whitespace().collect();
    let road = words[usize::from(words.first().is_some_and(|w| zip(w)))..].join(" ");
    let mut words = road.split(' ');
    let si = words.next()?;
    let district = |word: &str| {
        // si, gun, gu: the last syllable's code point (the source stays free of Hangul).
        word.chars()
            .last()
            .is_some_and(|c| [0xC2DC, 0xAD70, 0xAD6C].contains(&u32::from(c)))
            || ["-si", "-gun", "-gu"]
                .iter()
                .any(|end| word.to_ascii_lowercase().ends_with(end))
    };
    let mut sgg: Vec<&str> = words.take_while(|word| district(word)).take(2).collect();
    // Sejong has no city, county or district: its province stands for its district too.
    let sejong = RULES
        .sejong_provinces
        .iter()
        .any(|name| name.eq_ignore_ascii_case(si));
    if sgg.is_empty() && sejong {
        sgg.push(si);
    }
    (!sgg.is_empty()).then(|| {
        serde_json::json!({
            "source": "MANUAL_UNVERIFIED", "road_addr_part1": road, "si_nm": si,
            "sgg_nm": sgg.join(" "),
        })
        .to_string()
    })
}

/// A row's fact cells: what reads, and the targets that do not.
#[must_use]
pub fn read_facts(
    raw: &BTreeMap<String, String>,
    catalogs: &FactCatalogs,
) -> (BTreeMap<String, String>, Vec<String>) {
    let mut facts = BTreeMap::new();
    let mut unread = Vec::new();
    for (target, text) in raw {
        match read_fact(target, text, catalogs) {
            Some(value) => {
                facts.insert(target.clone(), value);
            }
            None if !text.trim().is_empty() => unread.push(target.clone()),
            None => {}
        }
    }
    (facts, unread)
}

/// Holds facts the person's record contradicts: a first hire date after the hire
/// date, and a residence status beside no foreign nationality (the status the row
/// gives is held; with the status recorded already, a nationality that leaves it
/// without one is held instead).
pub fn hold_inconsistent(
    facts: &mut BTreeMap<String, String>,
    unread: &mut Vec<String>,
    (nationality, residence): (Option<&str>, Option<&str>),
    hire: Option<time::Date>,
) {
    let late_first = facts
        .get("first_hire_date")
        .and_then(|day| parse_import_date(day))
        .is_some_and(|first| validate_first_hire(first, hire).is_err());
    let in_force = facts.get("nationality").map(String::as_str).or(nationality);
    let stateless = (facts.contains_key("residence_status") || residence.is_some())
        && validate_residence_nationality(in_force).is_err();
    let contradicted = if facts.contains_key("residence_status") {
        "residence_status"
    } else {
        "nationality"
    };
    for (held, field) in [(late_first, "first_hire_date"), (stateless, contradicted)] {
        if held && facts.remove(field).is_some() {
            unread.push(field.to_owned());
        }
    }
    unread.sort();
    unread.dedup();
}

/// A new person's facts as first records, with the ones held back named.
#[must_use]
pub fn first_records(
    row: &super::plan::ImportRow,
    hire: Option<time::Date>,
) -> (Vec<super::plan::FactChange>, Vec<String>) {
    let (mut facts, mut unread) = (row.facts.clone(), row.facts_unread.clone());
    hold_inconsistent(&mut facts, &mut unread, (None, None), hire);
    let first = (facts.into_iter())
        .map(|(field, to)| super::plan::FactChange {
            field,
            from: None,
            to,
        })
        .collect();
    (first, unread)
}

#[cfg(test)]
#[path = "facts_tests.rs"]
mod tests;
