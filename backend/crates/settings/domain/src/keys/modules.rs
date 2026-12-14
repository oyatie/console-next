// SPDX-License-Identifier: LicenseRef-Proprietary
//! Tenant module activation defaults; effective-dated overrides remain authoritative.
macro_rules! modules { ([$($acc:tt)*] $($rest:tt)*) => { roster! { [$($acc)*
    ModuleBenefitsEnabled => "module.benefits.enabled" = D::bool(true, Neutral).scope_ceiling(crate::definition::ScopeCeiling::Tenant);
    ModuleWorkOrdersEnabled => "module.work_orders.enabled" = D::bool(true, Neutral).scope_ceiling(crate::definition::ScopeCeiling::Tenant);
    ModuleEquipmentEnabled => "module.equipment.enabled" = D::bool(true, Neutral).scope_ceiling(crate::definition::ScopeCeiling::Tenant);
    ModuleSalesEnabled => "module.sales.enabled" = D::bool(true, Neutral).scope_ceiling(crate::definition::ScopeCeiling::Tenant);
    ModuleConsultingEnabled => "module.consulting.enabled" = D::bool(true, Neutral).scope_ceiling(crate::definition::ScopeCeiling::Tenant);
    ModuleReportingEnabled => "module.reporting.enabled" = D::bool(true, Neutral).scope_ceiling(crate::definition::ScopeCeiling::Tenant);
    ModuleCalendarEnabled => "module.calendar.enabled" = D::bool(true, Neutral).scope_ceiling(crate::definition::ScopeCeiling::Tenant);
    ModuleInspectionsEnabled => "module.inspections.enabled" = D::bool(true, Neutral).scope_ceiling(crate::definition::ScopeCeiling::Tenant);
    ModulePollsEnabled => "module.polls.enabled" = D::bool(true, Neutral).scope_ceiling(crate::definition::ScopeCeiling::Tenant);
    ModuleNoticesEnabled => "module.notices.enabled" = D::bool(true, Neutral).scope_ceiling(crate::definition::ScopeCeiling::Tenant);
    ModuleSupportDeskEnabled => "module.support_desk.enabled" = D::bool(true, Neutral).scope_ceiling(crate::definition::ScopeCeiling::Tenant);
    ModuleComplianceEnabled => "module.compliance.enabled" = D::bool(true, Neutral).scope_ceiling(crate::definition::ScopeCeiling::Tenant);
    ModuleEvaluationEnabled => "module.evaluation.enabled" = D::bool(true, Neutral).scope_ceiling(crate::definition::ScopeCeiling::Tenant);
    ModuleIntegrityEnabled => "module.integrity.enabled" = D::bool(true, Neutral).scope_ceiling(crate::definition::ScopeCeiling::Tenant);
    ModuleNotificationsEnabled => "module.notifications.enabled" = D::bool(true, Neutral).scope_ceiling(crate::definition::ScopeCeiling::Tenant);
    ModulePayrollEnabled => "module.payroll.enabled" = D::bool(true, Neutral);
] $($rest)* } }; }
