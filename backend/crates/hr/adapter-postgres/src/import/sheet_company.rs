// SPDX-License-Identifier: LicenseRef-Proprietary
//! A sheet with two legal entity columns (a short company name beside the registered one):
//! the row's legal entity is the formal name, the one with a corporate form, and the short
//! name is kept as what the file also calls it. It never becomes a second legal entity.

use console_entity_domain::names::{name_key, width_key};
use console_hr_domain::import::classification::{
    employee_import_target_for_header, normalize_header_label,
};
use console_hr_domain::import::detect::ColumnPlan;
use console_hr_domain::import::grid::GridRow;
use console_hr_domain::import::rrn::is_rrn_value;

/// The formal name another legal entity column gives a row whose mapped column does not.
pub(super) struct Formal {
    pub text: String,
    pub column: u32,
    pub label: String,
    /// The mapped column's short name, when the row has one.
    pub alias: Option<String>,
}

/// The row's formal legal entity name from a second column the catalogue reads as the legal
/// entity, when the mapped column's is not one. Only one column maps to the legal entity, so
/// the others stay unmapped whether detected or confirmed; one mapped elsewhere is not read.
pub(super) fn formal(row: &GridRow, plans: &[ColumnPlan], mapped: Option<u32>) -> Option<Formal> {
    // Both texts are staged with the row, so a national ID in either is never read.
    let text =
        |column: u32| Some(row.text(column)).filter(|t| !t.trim().is_empty() && !is_rrn_value(t));
    let short = mapped.and_then(text);
    if short.as_deref().is_some_and(is_formal) {
        return None;
    }
    let other = (plans.iter())
        .filter(|p| p.target.is_none())
        .filter(|p| Some(p.column) != mapped)
        .filter(|p| {
            employee_import_target_for_header(&normalize_header_label(&p.label)) == Some("company")
        })
        .find_map(|p| text(p.column).filter(|t| is_formal(t)).map(|t| (p, t)))?;
    Some(Formal {
        text: other.1,
        column: other.0.column,
        label: other.0.label.clone(),
        alias: short,
    })
}

/// A registered company's name: it carries its corporate form.
fn is_formal(name: &str) -> bool {
    if name_key(name) != width_key(name) {
        return true;
    }
    (name.split(|c: char| c.is_whitespace() || c == ','))
        .rfind(|word| !word.trim_matches('.').is_empty())
        .is_some_and(console_hr_domain::import::setup_org::is_corporate_form)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use console_hr_domain::import::detect::{ColumnPlan, MappingSource};
    use console_hr_domain::import::grid::{Cell, GridRow};

    fn plan(column: u32, label: &str, target: Option<&'static str>) -> ColumnPlan {
        ColumnPlan {
            column,
            label: label.into(),
            target,
            source: MappingSource::Catalog,
        }
    }

    fn row(cells: &[&str]) -> GridRow {
        GridRow {
            index: 1,
            cells: (cells.iter().enumerate())
                .map(|(c, t)| (u32::try_from(c).unwrap(), Cell::Text((*t).into())))
                .collect(),
        }
    }

    #[test]
    fn the_formal_name_beside_a_short_one_is_the_legal_entity_and_the_short_one_its_alias() {
        let plans = [plan(0, "company", Some("company")), plan(1, "entity", None)];
        let formal = super::formal(&row(&["GANATECH", "Ganatech Co., Ltd."]), &plans, Some(0));
        let formal = formal.unwrap();
        assert_eq!(
            (formal.text.as_str(), formal.column),
            ("Ganatech Co., Ltd.", 1)
        );
        assert_eq!(formal.alias.as_deref(), Some("GANATECH"));
    }

    #[test]
    fn the_mapped_column_stays_when_it_is_formal_or_the_other_is_not() {
        let plans = [plan(0, "company", Some("company")), plan(1, "entity", None)];
        for cells in [
            ["Ganatech Inc.", "Ganatech Co., Ltd."],
            ["GANATECH", "GANA"],
            ["GANATECH", ""],
        ] {
            assert!(
                super::formal(&row(&cells), &plans, Some(0)).is_none(),
                "{cells:?}"
            );
        }
    }

    #[test]
    fn a_column_confirmed_unmapped_is_read_and_one_mapped_elsewhere_or_another_field_is_not() {
        let mut confirmed = plan(1, "entity", None);
        confirmed.source = MappingSource::Operator;
        let cells = row(&["GANATECH", "Ganatech Co., Ltd."]);
        let company = plan(0, "company", Some("company"));
        let read = super::formal(&cells, &[company.clone(), confirmed], Some(0));
        assert_eq!(read.map(|f| f.text).as_deref(), Some("Ganatech Co., Ltd."));
        let mut elsewhere = plan(1, "entity", Some("workplace"));
        elsewhere.source = MappingSource::Operator;
        assert!(super::formal(&cells, &[company.clone(), elsewhere], Some(0)).is_none());
        let note = plan(1, "note", None);
        assert!(super::formal(&cells, &[company, note], Some(0)).is_none());
    }

    #[test]
    fn corporate_forms_are_read_in_either_script() {
        for name in [
            "Ganatech Co., Ltd.",
            "Ganatech Co.,Ltd.",
            "GANATECH INC",
            "Gana Corp.",
        ] {
            assert!(super::is_formal(name), "{name}");
        }
        for name in ["GANATECH", "Zinc Works", "Synthetic One Co."] {
            assert!(!super::is_formal(name), "{name}");
        }
    }
}
