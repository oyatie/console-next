// SPDX-License-Identifier: LicenseRef-Proprietary
import type { Requirement } from "../reference/authz/domain/access";
import { routeAccess } from "./route-operation-access";
export { overtimeReadAccess } from "./route-operation-access";
export { alternativeRouteReads, routeReads } from "./route-read-data";

/** Served routes require their own server permission decision before the register reads. */
export const proposeEvidenceAccess = { servedCapability: "served_compliance_evidence_link" } as const;
export const evidenceBindingsAccess = { servedCapability: "served_compliance_evidence" } as const;
export const complianceCatalogAccess = { servedCapability: "served_compliance_catalog" } as const;
export const manageComplianceAccess = { servedCapability: "served_compliance_catalog_manage" } as const;
export const payrollOutlookAccess = { servedCapability: "analytics_projection" } as const;
export const recordLifecycleAccess = { servedCapability: "lifecycle_manage" } as const;
export const workOrderAccess = { servedCapability: "served_work_orders" } as const;
export const workPlanAccess = { servedCapability: "served_work_plans" } as const;
export const equipmentAccess = { servedCapability: "served_equipment" } as const;
export const equipmentImportAccess = { servedCapability: "served_equipment_import" } as const;
export const rentalsAccess = { servedCapability: "served_rentals" } as const;
export const rentalRecordAccess = { servedCapability: "served_rental_record" } as const;
export const salesAccess = { servedCapability: "served_sales_manage" } as const;
export const kpiAccess = { servedCapability: "served_reporting_kpi" } as const;
export const diaryAccess = { servedCapability: "served_work_diary" } as const;
export const consultingEntryAccess = { servedCapability: "served_consulting_entry" } as const;
export const consultingEngagementAccess = { servedCapability: "served_consulting" } as const;
export const noticeAccess = { servedCapability: "served_notices" } as const;
export const mailSettingsAccess = { servedCapability: "served_mail_settings" } as const;
export const notificationsAccess = { servedCapability: "served_notification_center" } as const;
export const pollsAccess = { servedCapability: "served_polls" } as const;
export const supportDeskAccess = { servedCapability: "served_support_desk" } as const;
export const supportIntakeAccess = { servedCapability: "served_support_intake" } as const;
export const inspectionSchedulesAccess = { servedCapability: "served_inspection_schedules" } as const;
export const inspectionRoundsAccess = { servedCapability: "served_inspection_rounds" } as const;
export const evaluationCyclesAccess = { servedCapability: "served_evaluation_cycles" } as const;
export const createEvaluationAccess = { servedCapability: "served_evaluation_cycle_create" } as const;
export const evaluationTasksAccess = { servedCapability: "served_evaluation_tasks" } as const;
export const restrictedAuditAccess = { servedCapability: "restricted_audit_stream" } as const;
export const calendarAccess = { servedCapability: "served_calendar" } as const;
export const benefitsAccess = { servedCapability: "served_benefit_catalog" } as const;
export const locationLedgerAccess = { servedCapability: "served_location_consent_ledger" } as const;
export const integrityFindingsAccess = { servedCapability: "served_integrity_findings" } as const;
export const evidenceVaultAccess = { servedCapability: "documents" } as const;

/** Request inventory for route verification; the browser only needs the admission map. */
export const servedRouteReads = {
  "/compliance/evidence/new": { access: proposeEvidenceAccess, reads: ["/api/v1/me/authz"] },
  "/compliance/evidence": { access: evidenceBindingsAccess, reads: ["/api/v1/compliance/evidence-bindings"] },
  "/compliance": { access: complianceCatalogAccess, reads: ["/api/v1/compliance/frameworks", "/api/v1/compliance/obligations"] },
  "/compliance/new": { access: manageComplianceAccess, reads: ["/api/v1/me/authz"] },
  "/payroll/outlook": { access: payrollOutlookAccess, reads: ["/api/v1/analytics/projection"], method: "post" },
  "/audit/lifecycles/$objectType/$objectId": { access: recordLifecycleAccess, reads: ["/api/v1/lifecycles/{objectType}/{objectId}"] },
  "/work-orders": { access: workOrderAccess, reads: ["/api/v1/work-orders"] },
  "/work-orders/$workOrderId": { access: workOrderAccess, reads: ["/api/v1/work-orders/{workOrderId}"] },
  "/work-plans": { access: workPlanAccess, reads: ["/api/daily-work-plans"] },
  "/equipment": { access: equipmentAccess, reads: ["/api/v1/equipment/list"] },
  "/equipment/$id": { access: equipmentAccess, reads: ["/api/v1/equipment/{id}"] },
  "/equipment/import": { access: equipmentImportAccess, reads: ["/api/v1/me/authz"] },
  "/equipment-3r/units": { access: rentalsAccess, reads: ["/api/v1/equipment-3r/units"] },
  "/equipment-3r/rental-cases": { access: rentalsAccess, reads: ["/api/v1/equipment-3r/rental-cases"] },
  "/equipment-3r/rental-cases/$caseId": { access: rentalRecordAccess, reads: ["/api/v1/equipment-3r/rental-cases/{case_id}"] },
  "/sales/listings": { access: salesAccess, reads: ["/api/v1/sales/listings"] },
  "/sales/inquiries": { access: salesAccess, reads: ["/api/v1/sales/inquiries"] },
  "/reports/kpi": { access: kpiAccess, reads: ["/api/v1/kpi"] },
  "/reports/work-diary": { access: diaryAccess, reads: ["/api/v1/reporting/work-diary"] },
  "/consulting": { access: consultingEntryAccess, reads: ["/api/v1/consulting/engagements"] },
  "/consulting/engagements/$engagementId": { access: consultingEngagementAccess, reads: ["/api/v1/consulting/engagements/{engagement_id}", "/api/v1/consulting/engagements/{engagement_id}/history"] },
  "/notices": { access: noticeAccess, reads: ["/api/v1/notices"] },
  "/notices/$id": { access: noticeAccess, reads: ["/api/v1/notices/{id}"] },
  "/settings/mail": { access: mailSettingsAccess, reads: ["/api/v1/mail/account"] },
  "/notifications": { access: notificationsAccess, reads: ["/api/v1/me/notifications"] },
  "/polls": { access: pollsAccess, reads: ["/api/v1/collaboration/polls"] },
  "/support": { access: supportDeskAccess, reads: ["/api/v1/support/tickets"] },
  "/support/request": { access: supportIntakeAccess, reads: ["/api/v1/me/authz"] },
  "/inspections": { access: inspectionSchedulesAccess, reads: ["/api/v1/inspections/schedules"] },
  "/me/inspections": { access: inspectionRoundsAccess, reads: ["/api/v1/inspections/my-schedules"] },
  "/evaluation": { access: evaluationCyclesAccess, reads: ["/api/v1/evaluation/cycles"] },
  "/evaluation/cycles/$cycleId": { access: evaluationCyclesAccess, reads: ["/api/v1/evaluation/cycles/{cycle_id}", "/api/v1/evaluation/cycles/{cycle_id}/preflight"] },
  "/evaluation/new": { access: createEvaluationAccess, reads: ["/api/v1/me/authz"] },
  "/evaluation/subjects/$subjectId": { access: evaluationTasksAccess, reads: ["/api/v1/evaluation/my-tasks", "/api/v1/evaluation/subjects/{subject_id}"] },
  "/me/evaluations": { access: evaluationTasksAccess, reads: ["/api/v1/evaluation/my-tasks"] },
  "/audit/restricted": { access: restrictedAuditAccess, reads: ["/api/v1/audit-streams/ceo-covert/events", "/api/v1/audit-streams/ceo-covert/access-events"] },
  "/calendar": { access: calendarAccess, reads: ["/api/v1/collaboration/calendar/events"] },
  "/benefits": { access: benefitsAccess, reads: ["/api/v1/benefit-catalog/items"] },
  "/audit/location-consents": { access: locationLedgerAccess, reads: ["/api/v1/location-consents/ledger"] },
  "/audit/findings": { access: integrityFindingsAccess, reads: ["/api/v1/integrity/findings"] },
  "/audit/evidence": { access: evidenceVaultAccess, reads: ["/api/v1/evidence/objects"] },
} as const;

export function readRequirement(path: keyof typeof routeAccess): Requirement | { allOf: readonly Requirement[] } {
  return routeAccess[path];
}
