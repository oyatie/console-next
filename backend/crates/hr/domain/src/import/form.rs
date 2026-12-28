// SPDX-License-Identifier: LicenseRef-Proprietary
//! The standardized employee import form: one description, the shared catalog
//! `packages/i18n/src/catalogs/employee-import-form.json`, that the server writes as a workbook, the web spreadsheet draws as its columns and
//! the importer reads back. A workbook carrying the form's marker sheet maps every
//! column of its roster sheet by field key, as long as the header row still reads
//! exactly as the marker recorded it; otherwise the sheet is detected like any other.

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use super::detect::known_target;
use super::fields::{ValueFormat, ValueType};
use super::pii::import_header_match_key;
use super::tier::{SpecTiers, Tier};

/// The marker's first cell: this workbook is our form.
pub const FORM_ID: &str = "console.employee_import_form";
/// The hidden sheet that names the form, its version and its columns.
pub const MARKER_SHEET: &str = "console_form";
/// The hidden sheet holding the dropdown lists.
pub const LISTS_SHEET: &str = "console_lists";

#[derive(Debug, Deserialize)]
pub struct Text {
    pub en: String,
    pub ko: String,
}

impl Text {
    #[must_use]
    pub fn get(&self, ko: bool) -> &str {
        if ko { &self.ko } else { &self.en }
    }
}

#[derive(Debug, Deserialize)]
pub struct SpecSheets {
    pub roster: Text,
    pub instructions: Text,
}

#[derive(Debug, Deserialize)]
pub struct SpecOption {
    pub code: String,
    /// The word a Korean form writes, when not its Korean label.
    #[serde(default)]
    pub ko: Option<String>,
    pub label: Text,
}

#[derive(Debug, Deserialize)]
pub struct SpecOptions {
    #[serde(rename = "enum")]
    pub enum_type: String,
    pub values: Vec<SpecOption>,
}

/// Whether a column is required comes from its field's tier, not from here.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpecColumn {
    pub key: String,
    /// Equal to the web catalog's `import.target.<key>` (a web test keeps them equal).
    pub label: Text,
    /// Labels an earlier form wrote for this column, so a form downloaded before a rename still maps.
    #[serde(default)]
    pub formerly: Vec<String>,
    /// Input help shown when the cell is selected.
    #[serde(default)]
    pub prompt: Option<Text>,
    #[serde(default)]
    pub options: Option<SpecOptions>,
}

#[derive(Debug, Deserialize)]
pub struct FormSpec {
    #[serde(rename = "_license")]
    _license: String,
    pub id: String,
    pub version: u32,
    pub sheets: SpecSheets,
    pub filename: Text,
    /// Input help on every date column.
    pub date_prompt: Text,
    pub columns: Vec<SpecColumn>,
    pub tiers: SpecTiers,
    pub instructions: SpecInstructions,
}

#[derive(Debug, Deserialize)]
pub struct SpecInstructions {
    pub en: Vec<SpecLine>,
    pub ko: Vec<SpecLine>,
}

/// An instruction line; the two a form writes when its department, legal entity and
/// workplace lists all hold the console's names (`listed`) and when one is empty; or the
/// legend the columns follow, listed by tier.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum SpecLine {
    Plain(String),
    Lists { listed: String, unlisted: String },
    Tiers { tiers: String },
}

static SPEC: LazyLock<FormSpec> = LazyLock::new(|| {
    // A corrupt built-in form must fail closed; the tests below parse it.
    #[expect(clippy::expect_used)]
    serde_json::from_str(include_str!(
        "../../../../../../packages/i18n/src/catalogs/employee-import-form.json"
    ))
    .expect("embedded employee import form must match its typed schema")
});

#[must_use]
pub fn form_spec() -> &'static FormSpec {
    &SPEC
}

/// One value a fixed-value column takes: `value` is what a cell holds, `label` its words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FormOption {
    pub value: String,
    pub label: String,
}

/// One column of the form in the requester's language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FormColumn {
    pub key: &'static str,
    pub label: String,
    /// The header cell as the workbook writes it (a required column carries ` *`).
    pub header: String,
    pub required: bool,
    pub tier: Tier,
    pub kind: &'static str,
    pub format: &'static str,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<FormOption>,
}

const fn format_name(format: &ValueFormat) -> &'static str {
    match format {
        ValueFormat::Text => "text",
        ValueFormat::IsoDate => "iso_date",
        ValueFormat::DecimalDays => "decimal_days",
        ValueFormat::DecimalHours => "decimal_hours",
        ValueFormat::CatalogueLabel => "catalogue_label",
        ValueFormat::E164 => "e164",
        ValueFormat::BusinessRegistrationNumber => "business_registration_number",
        ValueFormat::ResidentRegistrationNumber => "resident_registration_number",
    }
}

/// The form's columns, in order, worded for Korean (`ko`) or English.
///
/// # Panics
/// Never for the embedded form: a key outside the field catalogue fails its tests.
#[must_use]
pub fn form_columns(ko: bool) -> Vec<FormColumn> {
    SPEC.columns
        .iter()
        .filter_map(|column| {
            let field = super::classification::employee_import_field_for_target(&column.key)?;
            let options: Vec<FormOption> = column
                .options
                .iter()
                .flat_map(|o| &o.values)
                .map(|o| FormOption {
                    value: if ko {
                        o.ko.as_ref().unwrap_or(&o.label.ko)
                    } else {
                        &o.code
                    }
                    .clone(),
                    label: o.label.get(ko).to_owned(),
                })
                .collect();
            let kind = match (field.target, &field.value_type, &field.format) {
                ("org_unit", ..) => "unit",
                ("workplace", ..) => "workplace",
                ("company", ..) => "company",
                _ if !options.is_empty() => "choice",
                (_, ValueType::Date, _) => "date",
                (_, _, ValueFormat::ResidentRegistrationNumber) => "identity",
                (_, _, ValueFormat::E164) => "phone",
                _ => "text",
            };
            let label = column.label.get(ko).to_owned();
            let required = field.tier == Tier::Required;
            Some(FormColumn {
                key: field.target,
                header: if required {
                    format!("{label} *")
                } else {
                    label.clone()
                },
                label,
                required,
                tier: field.tier,
                kind,
                format: format_name(&field.format),
                options,
            })
        })
        .collect()
}

/// The code a cell names when it is one of the form's own list entries for
/// `key`: its code, the word the Korean form writes, or its label in either
/// language. Read exactly: our own words are not a synonym list.
#[must_use]
pub fn form_option_code(key: &str, text: &str) -> Option<&'static str> {
    let wanted = import_header_match_key(text);
    SPEC.columns
        .iter()
        .filter(|c| c.key == key)
        .flat_map(|c| &c.options)
        .flat_map(|o| &o.values)
        .find(|o| {
            [
                Some(&o.code),
                o.ko.as_ref(),
                Some(&o.label.ko),
                Some(&o.label.en),
            ]
            .into_iter()
            .flatten()
            .any(|word| import_header_match_key(word) == wanted)
        })
        .map(|o| o.code.as_str())
}

/// The word the Korean form writes for one code of a list column: what [`form_option_code`]
/// reads back. `None` for a code the form does not offer.
#[must_use]
pub fn form_option_word(key: &str, code: &str) -> Option<&'static str> {
    (SPEC.columns.iter().filter(|c| c.key == key))
        .flat_map(|c| &c.options)
        .flat_map(|o| &o.values)
        .find(|o| o.code == code)
        .map(|o| o.ko.as_ref().unwrap_or(&o.label.ko).as_str())
}

/// A field's heading in a Korean file: the form's own, else the first one the import reads.
#[must_use]
pub fn korean_heading(key: &str) -> Option<&'static str> {
    let label = |c: &'static SpecColumn| (c.key == key).then_some(c.label.ko.as_str());
    (SPEC.columns.iter().find_map(label)).or_else(|| {
        let field = super::classification::employee_import_field_for_target(key)?;
        field.aliases.first().copied()
    })
}

/// The field a header names when it is one of the form's own labels (either
/// language, with or without the required mark). Our own form's labels are a
/// suggestion source like the field keys; they are not a synonym list.
#[must_use]
pub fn form_target_for_header(header: &str) -> Option<&'static str> {
    let key = import_header_match_key(header);
    let key = key.trim_end_matches('*');
    if key.is_empty() {
        return None;
    }
    SPEC.columns
        .iter()
        .find(|c| {
            [&c.label.en, &c.label.ko]
                .into_iter()
                .chain(&c.formerly)
                .any(|l| import_header_match_key(l) == key)
        })
        .and_then(|c| known_target(&c.key))
}

#[path = "form_marker.rs"]
mod marker;
pub use marker::{FormMarker, is_reserved_sheet, marker_rows, read_marker};

#[cfg(test)]
#[path = "form_tests.rs"]
mod tests;
