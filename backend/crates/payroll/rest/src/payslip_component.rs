// SPDX-License-Identifier: LicenseRef-Proprietary
//! JSON for one statutory deduction component and its citation.
use console_payroll_domain::{Instrument, StatutoryComponent};
use serde_json::{Value, json};

pub(crate) fn component_json(component: &StatutoryComponent) -> Value {
    json!({
        "code": format!("{:?}", component.code),
        "label_ko": component.label_ko,
        "basis_kind": format!("{:?}", component.basis),
        "basis_won": component.basis_won,
        "rate_num": component.rate_num,
        "rate_den": component.rate_den,
        "total_won": component.total_won,
        "employee_won": component.employee_won,
        "employer_won": component.employer_won,
        "employer_only": component.employer_only,
        "provisional": component.provisional,
        "blocked_by": component.blocked_by,
        "total_rounding": component.total_rounding_unit,
        "employee_rounding": component.employee_rounding_unit,
        "instrument": instrument_json(&component.instrument),
        "share_instrument": component.share_instrument.as_ref().map(instrument_json),
        "provenance_ko": component.provenance,
    })
}

pub(crate) fn instrument_json(instrument: &Instrument) -> Value {
    json!({
        "name_ko": instrument.name_ko,
        "article_ko": instrument.article_ko,
        "promulgation_ko": instrument.promulgation_ko,
        "enforced_on": instrument.enforced_on.to_string(),
        "url": instrument.url,
        "retrieved_on": instrument.retrieved_on.to_string(),
    })
}
