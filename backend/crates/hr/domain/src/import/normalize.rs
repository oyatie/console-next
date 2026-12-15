//! IMPORT-2 typed normalisation of the cells a plan decides on: employment
//! status, leave type and employee number. A text the catalog does not know is
//! `None`, and the dry run turns that into a needs-review item the operator
//! maps (remembered per tenant); nothing is guessed.

use super::classification::import_header_match_key;
use crate::lifecycle::leave_facts::LEAVE_TYPES;

/// The statuses an import records as a setup fact (decisions #26).
pub const STATUS_CODES: [&str; 4] = ["ACTIVE", "ON_LEAVE", "EXITED", "PRE_HIRE"];

const STATUS_WORDS: &[(&str, &str)] = &[
    ("재직", "ACTIVE"),
    ("재직중", "ACTIVE"),
    ("근무", "ACTIVE"),
    ("근무중", "ACTIVE"),
    ("active", "ACTIVE"),
    ("휴직", "ON_LEAVE"),
    ("휴직중", "ON_LEAVE"),
    ("on_leave", "ON_LEAVE"),
    ("퇴사", "EXITED"),
    ("퇴직", "EXITED"),
    ("퇴사자", "EXITED"),
    ("퇴직자", "EXITED"),
    ("exited", "EXITED"),
    ("입사예정", "PRE_HIRE"),
    ("pre_hire", "PRE_HIRE"),
];

const LEAVE_WORDS: &[(&str, &str)] = &[
    ("육아휴직", "CHILDCARE"),
    ("육아", "CHILDCARE"),
    ("출산전후휴가", "MATERNITY"),
    ("출산휴가", "MATERNITY"),
    ("출산", "MATERNITY"),
    ("질병휴직", "ILLNESS"),
    ("병가", "ILLNESS"),
    ("질병", "ILLNESS"),
    ("개인휴직", "PERSONAL"),
    ("개인사유", "PERSONAL"),
    ("개인", "PERSONAL"),
    ("기타", "OTHER"),
];

/// W02: employment type labels with one meaning in a Korean roster. A label that
/// could mean two codes is not here: it is asked, with [`EMPLOYMENT_TYPE_LIKELY`]
/// first among the choices. The codes themselves map too.
const EMPLOYMENT_TYPE_WORDS: &[(&str, &str)] = &[
    ("정규", "REGULAR"),
    ("정규직", "REGULAR"),
    ("정규직원", "REGULAR"),
    ("정직원", "REGULAR"),
    ("상용", "REGULAR"),
    ("상용직", "REGULAR"),
    ("계약", "CONTRACT"),
    ("계약직", "CONTRACT"),
    ("기간제", "CONTRACT"),
    ("기간제근로자", "CONTRACT"),
    ("파트타임", "PART_TIME"),
    ("시간제", "PART_TIME"),
    ("단시간", "PART_TIME"),
    ("단시간근로자", "PART_TIME"),
    ("인턴", "INTERN"),
    ("일용", "DAILY"),
    ("일용직", "DAILY"),
    ("임원", "EXECUTIVE"),
    ("프리랜서", "FREELANCE"),
    ("파견", "DISPATCHED_IN"),
    ("파견직", "DISPATCHED_IN"),
];

/// W02: labels that are asked, with this code offered first.
const EMPLOYMENT_TYPE_LIKELY: &[(&str, &str)] = &[
    ("촉탁", "CONTRACT"),
    ("촉탁직", "CONTRACT"),
    ("아르바이트", "PART_TIME"),
    ("알바", "PART_TIME"),
    ("도급", "OUTSOURCED_ON_SITE"),
    ("용역", "OUTSOURCED_ON_SITE"),
    ("위촉", "FREELANCE"),
];

fn lookup(
    words: &[(&str, &'static str)],
    codes: &[&'static str],
    text: &str,
) -> Option<&'static str> {
    let key = import_header_match_key(text);
    codes
        .iter()
        .find(|code| import_header_match_key(code) == key)
        .copied()
        .or_else(|| {
            words
                .iter()
                .find(|(word, _)| import_header_match_key(word) == key)
                .map(|(_, code)| *code)
        })
}

/// An employment status cell as a status code; `None`: not in the catalog.
#[must_use]
pub fn status_code(text: &str) -> Option<&'static str> {
    super::form::form_option_code("employment_status", text)
        .or_else(|| lookup(STATUS_WORDS, &STATUS_CODES, text))
}

/// A leave type cell as a `LEAVE_TYPES` code; `None`: not in the catalog.
#[must_use]
pub fn leave_type_code(text: &str) -> Option<&'static str> {
    super::form::form_option_code("leave_type", text)
        .or_else(|| lookup(LEAVE_WORDS, &LEAVE_TYPES, text))
}

/// An employment type cell as an employment type code: the code itself or a
/// label with one meaning (W02); `None`: the operator is asked.
#[must_use]
pub fn employment_type_code(text: &str) -> Option<&'static str> {
    super::form::form_option_code("employment_type", text)
        .or_else(|| lookup(EMPLOYMENT_TYPE_WORDS, EMPLOYMENT_TYPE_CODES, text))
}

/// The choices offered for an employment type label nobody mapped: the likely
/// code first (if the label has one), then every code.
#[must_use]
pub fn employment_type_choices(text: &str) -> Vec<&'static str> {
    let likely = lookup(EMPLOYMENT_TYPE_LIKELY, &[], text);
    likely
        .into_iter()
        .chain(
            EMPLOYMENT_TYPE_CODES
                .iter()
                .copied()
                .filter(|c| Some(*c) != likely),
        )
        .collect()
}

const EMPLOYMENT_TYPE_CODES: &[&str] = &[
    "REGULAR",
    "CONTRACT",
    "PART_TIME",
    "INTERN",
    "DAILY",
    "EXECUTIVE",
    "DISPATCHED_IN",
    "OUTSOURCED_ON_SITE",
    "FREELANCE",
];

/// A known status or leave-type code by its own spelling (an operator's map).
#[must_use]
pub fn known_code(kind: &str, code: &str) -> Option<&'static str> {
    let codes: &[&'static str] = match kind {
        "status" => &STATUS_CODES,
        _ => &LEAVE_TYPES,
    };
    codes.iter().find(|c| **c == code).copied()
}

/// An employee number cell: trimmed, and a whole number Excel stored as a float
/// (`1001.0`) without its fraction. `None` when empty.
#[must_use]
pub fn employee_number(text: &str) -> Option<String> {
    let trimmed = text.trim();
    let whole = trimmed
        .strip_suffix(".0")
        .filter(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        .unwrap_or(trimmed);
    (!whole.is_empty()).then(|| whole.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shared list the web sheet is tested against is exactly what these readers accept
    /// besides the form's own list words, which the web sheet reads from the form itself.
    #[test]
    fn the_shared_spelling_list_is_every_spelling_the_readers_accept() {
        let shared: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../../packages/i18n/src/catalogs/import-value-spellings.json"
        ))
        .unwrap();
        let list =
            |field: &str| -> Vec<String> { serde_json::from_value(shared[field].clone()).unwrap() };
        let all = |codes: &[&str], words: &[(&str, &str)]| -> Vec<String> {
            codes
                .iter()
                .copied()
                .chain(words.iter().map(|(word, _)| *word))
                .map(str::to_owned)
                .collect()
        };
        assert_eq!(list("employment_status"), all(&STATUS_CODES, STATUS_WORDS));
        assert_eq!(list("leave_type"), all(&LEAVE_TYPES, LEAVE_WORDS));
        assert_eq!(
            list("employment_type"),
            all(EMPLOYMENT_TYPE_CODES, EMPLOYMENT_TYPE_WORDS)
        );
        let id_types = list("id_type");
        assert!(
            id_types
                .iter()
                .all(|t| crate::profile::identity::parse_id_type_import(t).is_some())
        );
        for code in crate::profile::enums::IdType::ALL {
            assert!(id_types.iter().any(|t| t == code.as_str()), "{code:?}");
        }
        // The identity type has no value map: the web sheet checks it against this list, so the
        // list holds the form's own words for it in both languages too.
        let column = super::super::form::form_spec()
            .columns
            .iter()
            .find(|c| c.key == "id_type");
        for option in column
            .iter()
            .flat_map(|c| &c.options)
            .flat_map(|o| &o.values)
        {
            for word in [
                Some(&option.label.ko),
                Some(&option.label.en),
                option.ko.as_ref(),
            ]
            .into_iter()
            .flatten()
            {
                assert!(id_types.contains(word), "{word}");
            }
        }
        // The words that declare a pending hire without a number: every one the reader takes as
        // NOT_ISSUED, the form's own included.
        let not_issued = list("not_issued");
        for word in &not_issued {
            assert_eq!(
                crate::profile::identity::parse_id_type_import(word),
                Some(crate::profile::enums::IdType::NotIssued),
                "{word}"
            );
        }
        let option = column
            .iter()
            .flat_map(|c| &c.options)
            .flat_map(|o| &o.values)
            .find(|o| o.code == "NOT_ISSUED")
            .unwrap();
        for word in [&option.code, &option.label.ko, &option.label.en] {
            assert!(not_issued.contains(word), "{word}");
        }
        // And the other way: every listed identity type the reader takes as NOT_ISSUED is listed.
        for word in &id_types {
            if crate::profile::identity::parse_id_type_import(word)
                == Some(crate::profile::enums::IdType::NotIssued)
            {
                assert!(not_issued.contains(word), "{word}");
            }
        }
    }

    #[test]
    fn statuses_and_leave_types_map_by_catalog_only() {
        assert_eq!(status_code(" 재직 "), Some("ACTIVE"));
        assert_eq!(status_code("휴직 중"), Some("ON_LEAVE"));
        assert_eq!(status_code("ON_LEAVE"), Some("ON_LEAVE"));
        assert_eq!(status_code("퇴사"), Some("EXITED"));
        assert_eq!(status_code("파견"), None);
        assert_eq!(leave_type_code("육아휴직"), Some("CHILDCARE"));
        assert_eq!(leave_type_code("OTHER"), Some("OTHER"));
        assert_eq!(leave_type_code("연수"), None);
        assert_eq!(known_code("status", "EXITED"), Some("EXITED"));
        assert_eq!(known_code("leave_type", "EXITED"), None);
    }

    /// regression (W02): "regular employee" and "regular" came back unmapped and
    /// 300 people were applied with no employment type.
    #[test]
    fn regression_common_employment_type_labels_map_without_asking() {
        for (label, code) in [
            ("정규", "REGULAR"),
            ("정규직", "REGULAR"),
            (" 파견 직 ", "DISPATCHED_IN"),
            ("계약", "CONTRACT"),
            ("계약직", "CONTRACT"),
            ("기간제", "CONTRACT"),
            ("일용직", "DAILY"),
            ("contract", "CONTRACT"),
            ("PART_TIME", "PART_TIME"),
        ] {
            assert_eq!(employment_type_code(label), Some(code), "{label}");
        }
    }

    #[test]
    fn an_ambiguous_employment_type_label_is_asked_with_its_likely_code_first() {
        for label in ["촉탁", "용역", "아르바이트", "도급", "위촉", "무기계약", ""]
        {
            assert_eq!(employment_type_code(label), None, "{label}");
        }
        assert_eq!(employment_type_choices("촉탁")[0], "CONTRACT");
        assert_eq!(employment_type_choices("용역")[0], "OUTSOURCED_ON_SITE");
        let choices = employment_type_choices("무기계약");
        assert_eq!(
            choices, EMPLOYMENT_TYPE_CODES,
            "no likely code: catalog order"
        );
        assert_eq!(
            employment_type_choices("촉탁").len(),
            EMPLOYMENT_TYPE_CODES.len()
        );
    }

    #[test]
    fn the_employment_type_codes_are_the_profile_enum() {
        use crate::profile::enums::EmploymentType;
        let codes: Vec<_> = EmploymentType::ALL.iter().map(|c| c.as_str()).collect();
        assert_eq!(codes, EMPLOYMENT_TYPE_CODES);
        for (_, code) in EMPLOYMENT_TYPE_WORDS.iter().chain(EMPLOYMENT_TYPE_LIKELY) {
            assert!(EmploymentType::parse(code).is_ok(), "{code}");
        }
    }

    #[test]
    fn employee_numbers_lose_only_a_float_fraction() {
        assert_eq!(employee_number(" 1001.0 "), Some("1001".into()));
        assert_eq!(employee_number("E-1001"), Some("E-1001".into()));
        assert_eq!(employee_number("A.0"), Some("A.0".into()));
        assert_eq!(employee_number("  "), None);
    }
}
