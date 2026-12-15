// SPDX-License-Identifier: LicenseRef-Proprietary
//! Each form column's tier is its field's, from the one field catalogue.
#![allow(clippy::unwrap_used)]

use super::*;
use crate::import::classification::employee_import_field_for_target;
use crate::import::form::{form_columns, form_spec};

#[test]
fn every_form_column_takes_its_tier_from_the_field_catalogue() {
    for ko in [false, true] {
        let columns = form_columns(ko);
        for column in &columns {
            let field = employee_import_field_for_target(column.key).unwrap();
            assert_eq!(column.tier, field.tier, "{}", column.key);
            assert_eq!(column.required, column.tier == Tier::Required);
            assert_eq!(column.header.ends_with(" *"), column.required);
        }
        let of = |tier| -> Vec<_> {
            let keys = columns.iter().filter(|c| c.tier == tier).map(|c| c.key);
            keys.collect()
        };
        assert_eq!(of(Tier::Required), ["name", "rrn", "hire_date"]);
        assert_eq!(of(Tier::BeforeGoLive), ["company", "workplace"]);
    }
}

#[test]
fn every_tier_is_named_and_explained_in_both_languages() {
    for tier in TIERS {
        let words = form_spec().tiers.get(tier);
        for ko in [false, true] {
            assert!(!words.name.get(ko).is_empty(), "{tier:?}");
            assert!(!words.note.get(ko).is_empty(), "{tier:?}");
        }
    }
}

#[test]
fn a_field_the_mapping_must_map_is_a_required_field() {
    let catalogue = crate::import::fields::employee_import_catalogue();
    for field in catalogue.fields.iter().filter(|f| f.required) {
        assert_eq!(field.tier, Tier::Required, "{}", field.target);
    }
}
