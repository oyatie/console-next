//! GET /api/v1/access/catalog — the platform-fixed catalog, for option-first
//! role editors and grant sheets. Any signed-in account may read it.

use axum::Json;
use axum::extract::{Extension, State};
use console_platform_access::AccessError;
use console_platform_authz::Principal;
use console_platform_authz::access::{Domain, Level, NodeKind, action_group, enforced, tagged};
use console_platform_request_context::tenant_module::TenantModule;
use serde_json::{Value, json};

use crate::AccessRestState;
use crate::error::ApiResult;

pub(crate) async fn get_catalog(
    State(state): State<AccessRestState>,
    Extension(principal): Extension<Principal>,
) -> ApiResult<Json<Value>> {
    let service = &state.service;
    let modules = Domain::ALL.into_iter().filter_map(module).collect();
    let on = TenantModule::enabled_modules(service.pool(), principal.org_id, modules)
        .await
        .map_err(AccessError::from)?;
    let live = |domain, level| {
        service.line_released(domain, level) && module(domain).is_none_or(|m| on.contains(&m))
    };
    Ok(Json(catalog(service.held_domains(), live)))
}

/// The module whose screens a domain's lines open; `None` for what every customer has.
const fn module(domain: Domain) -> Option<TenantModule> {
    use Domain as D;
    Some(match domain {
        D::Notice => TenantModule::Notices,
        D::Evaluation => TenantModule::Evaluation,
        D::Integrity => TenantModule::Integrity,
        D::Consulting | D::ConsultingActions => TenantModule::Consulting,
        D::InspectionScheduling | D::InspectionRounds => TenantModule::Inspections,
        D::OrderRead
        | D::OrderIntake
        | D::OrderAssignment
        | D::OrderWork
        | D::OrderTarget
        | D::OrderReview
        | D::PlanRequest
        | D::PlanReview => TenantModule::WorkOrders,
        D::EquipmentRegister
        | D::EquipmentImport
        | D::EquipmentLedger
        | D::EquipmentQuotes
        | D::RentalObservation
        | D::RentalRegistration
        | D::RentalQuoting
        | D::RentalApproval
        | D::RentalDelivery
        | D::RentalInspection
        | D::RentalAssessment
        | D::RentalDisposition => TenantModule::Equipment,
        D::Org
        | D::HrBasic
        | D::Appointment
        | D::Exit
        | D::Attendance
        | D::Leave
        | D::Pay
        | D::Bank
        | D::Discipline
        | D::Sensitive
        | D::Documents
        | D::Access
        | D::Audit
        | D::Settings
        | D::Exceptions
        | D::Retention
        | D::Tenant
        | D::SupportAccess
        | D::TodoRequest => return None,
    })
}

/// `live` says whether this customer has the screens of a line: released, and its module on.
pub(crate) fn catalog(held: &[Domain], live: impl Fn(Domain, Level) -> bool) -> Value {
    let domains: Vec<Value> =
        Domain::ALL
            .into_iter()
            .map(|domain| {
                let mut operations: Vec<Value> = tagged()
                    .filter(|(_, d, _)| *d == domain)
                    .map(|(f, _, level)| json!({ "operation": f.as_str(), "level": level }))
                    .collect();
                // Record-level Cedar clearance is an action group, not a legacy Feature.
                operations.extend(domain.record_levels().iter().map(
                    |level| json!({ "operation": action_group(domain, *level), "level": level }),
                ));
                json!({
                    "domain": domain,
                    "grantable": domain.grantable() && !held.contains(&domain),
                    "levels": domain.offered(),
                    "operations": operations,
                    "enforced": enforced(domain)
                        .filter(|(level, _)| live(domain, *level))
                        .map(|(level, kinds)| json!({ "level": level, "scope_kinds": kinds }))
                        .collect::<Vec<_>>(),
                })
            })
            .collect();
    let scope_kinds: Vec<Value> = [
        NodeKind::Tenant,
        NodeKind::LegalEntity,
        NodeKind::Workplace,
        NodeKind::Department,
    ]
    .into_iter()
    .map(|kind| {
        json!({
            "kind": kind,
            "enforceable": kind.enforceable_in_pilot(),
            "descendants_only": true,
        })
    })
    .collect();
    json!({
        "domains": domains,
        "levels": Level::ALL,
        "scope_kinds": scope_kinds,
        "reason_domain": "role_change",
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn payroll_sensitive_and_evaluation_are_offered_without_unused_levels() {
        let c = super::catalog(&[], |_, _| true);
        for (domain, operations) in [
            (
                "pay",
                serde_json::json!([
                    {"operation":"payroll_run_read","level":"view"},
                    {"operation":"payroll_run_manage","level":"edit"}
                ]),
            ),
            (
                "sensitive",
                serde_json::json!([
                    {"operation":"sensitive::view","level":"view"},
                    {"operation":"sensitive::edit","level":"edit"},
                    {"operation":"sensitive::export","level":"export"}
                ]),
            ),
            // Reviewing is no level: the enrollment that names a reviewer is the authority.
            (
                "evaluation",
                serde_json::json!([
                    {"operation":"evaluation_read","level":"view"},
                    {"operation":"evaluation_manage","level":"edit"}
                ]),
            ),
        ] {
            let row = c["domains"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["domain"] == domain)
                .unwrap();
            assert_eq!(row["grantable"], true);
            assert_eq!(row["operations"], operations);
        }
    }

    #[test]
    fn a_todo_request_line_offers_only_asking() {
        let c = super::catalog(&[], |_, _| true);
        let row = c["domains"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["domain"] == "todo_request")
            .unwrap();
        assert_eq!(row["grantable"], true);
        assert_eq!(row["levels"], serde_json::json!(["edit"]));
        assert_eq!(
            row["operations"],
            serde_json::json!([{"operation":"todo_assign","level":"edit"}])
        );
    }

    #[test]
    fn the_catalog_lists_every_domain_and_marks_every_scope_kind_enforceable() {
        let c = super::catalog(&[], |_, _| true);
        assert_eq!(
            c["domains"].as_array().unwrap().len(),
            super::Domain::ALL.len()
        );
        let support = c["domains"]
            .as_array()
            .unwrap()
            .iter()
            .find(|domain| domain["domain"] == super::Domain::SupportAccess.as_str())
            .unwrap();
        assert_eq!(support["grantable"], true);
        assert_eq!(
            support["levels"],
            serde_json::json!([super::Level::Approve])
        );
        let hr = &c["domains"][1];
        assert_eq!(hr["domain"], "hr_basic");
        assert_eq!(
            hr["levels"],
            serde_json::json!(["view", "edit", "approve", "export"])
        );
        assert!(
            hr["operations"]
                .as_array()
                .unwrap()
                .iter()
                .any(|o| o["operation"] == "employee_directory_manage" && o["level"] == "edit")
        );
        let dept = &c["scope_kinds"][3];
        assert_eq!(dept["kind"], "DEPARTMENT");
        assert_eq!(
            dept["enforceable"], true,
            "AX-5: a 부서 subtree is enforced"
        );
        let discipline = c["domains"]
            .as_array()
            .unwrap()
            .iter()
            .find(|domain| domain["domain"] == super::Domain::Discipline.as_str())
            .unwrap();
        assert_eq!(discipline["grantable"], false, "discipline");
    }
}
