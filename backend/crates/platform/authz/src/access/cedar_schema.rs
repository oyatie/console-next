// SPDX-License-Identifier: LicenseRef-Proprietary
use super::catalog::{Domain, action_group};
use super::tags::tagged;

const APPLIES: &str =
    "appliesTo { principal: [Account], resource: [Tenant, LegalEntity, Workplace, Dept] };";

/// Tenant-wide setup editors and the live ops holder may read historical setup facts.
pub const GO_LIVE_RECEIPT_READ: &str = "onboarding_go_live_receipt_read";

pub const BULK_APPOINTMENT: &str = "bulk_appointment";
/// Intake reads use the same scoped personal-data administration permission as decisions.
pub const PRIVACY_REQUEST_INTAKE_READ: &str = "privacy_request_intake_read";
/// Who the line's work is about: the name, the number and the place of the people at its scope.
pub const PEOPLE_NAMES: &str = "people_names_read";
/// The same for the people who have left, by the lines whose work goes on after an exit.
pub const PAST_PEOPLE_NAMES: &str = "past_people_names_read";
/// Effective settings needed by signed-in clients, without administrative registry access.
pub const SETTINGS_RUNTIME_READ: &str = "settings_runtime_read";

/// Hours worked: the attendance right opens them on its own. The staff-card right did before
/// attendance had a view of its own, and keeps doing so.
pub const ATTENDANCE_READ: &str = "attendance_read";

/// The platform schema: the node hierarchy, grants, accounts, one action group
/// per offered (domain, level) and one action per tagged operation key.
#[must_use]
pub fn schema_source() -> String {
    let mut src = String::from(
        "entity Tenant = { org: String };\n\
         entity LegalEntity in [Tenant] = { org: String };\n\
         entity Workplace in [LegalEntity] = { org: String };\n\
         entity Dept in [Workplace, Dept] = { org: String };\n\
         entity Grant;\n\
         entity Account in [Grant] = { org: String, is_ops: Bool };\n",
    );
    for domain in Domain::ALL {
        for level in domain.offered() {
            src.push_str(&format!(
                "action \"{}\" {APPLIES}\n",
                action_group(domain, *level)
            ));
        }
    }
    for (feature, domain, level) in tagged() {
        src.push_str(&format!(
            "action \"{}\" in [\"{}\"] {APPLIES}\n",
            feature.as_str(),
            action_group(domain, level)
        ));
    }
    src.push_str(&format!("action \"{SETTINGS_RUNTIME_READ}\" {APPLIES}\n"));
    src.push_str(&format!(
        "action \"{BULK_APPOINTMENT}\" in [\"{}\", \"{}\"] {APPLIES}\n\
         action \"{}\" in [\"{}\", \"{}\"] {APPLIES}\n\
         action \"{}\" in [\"{}\"] {APPLIES}\n",
        action_group(Domain::HrBasic, super::catalog::Level::Edit),
        action_group(Domain::Appointment, super::catalog::Level::Edit),
        crate::cedar_pbac::actions::certificates::SETTINGS_READ,
        action_group(Domain::HrBasic, super::catalog::Level::Edit),
        action_group(Domain::Org, super::catalog::Level::Edit),
        crate::cedar_pbac::actions::certificates::SETTINGS_MANAGE,
        action_group(Domain::Org, super::catalog::Level::Edit),
    ));
    src.push_str(&format!(
        "action \"{ATTENDANCE_READ}\" in [\"{}\", \"{}\"] {APPLIES}\n",
        action_group(Domain::Attendance, super::catalog::Level::View),
        action_group(Domain::HrBasic, super::catalog::Level::View),
    ));
    src.push_str(&format!(
        "action \"{PRIVACY_REQUEST_INTAKE_READ}\" in [\"{}\"] {APPLIES}\n",
        action_group(Domain::HrBasic, super::catalog::Level::Edit),
    ));
    src.push_str(&format!(
        "action \"{GO_LIVE_RECEIPT_READ}\" in [\"{}\", \"{}\", \"{}\"] {APPLIES}\n",
        action_group(Domain::Org, super::catalog::Level::Edit),
        action_group(Domain::HrBasic, super::catalog::Level::Edit),
        action_group(Domain::Access, super::catalog::Level::Edit),
    ));
    for (action, past) in [(PEOPLE_NAMES, false), (PAST_PEOPLE_NAMES, true)] {
        let lines: Vec<_> = super::enforced::NAMES
            .iter()
            .filter(|(_, _, after_exit)| *after_exit || !past)
            .map(|(domain, level, _)| format!("\"{}\"", action_group(*domain, *level)))
            .collect();
        src.push_str(&format!(
            "action \"{action}\" in [{}] {APPLIES}\n",
            lines.join(", ")
        ));
    }
    src
}
