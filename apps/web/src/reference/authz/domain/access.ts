// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";

type AccessEffective = components["schemas"]["AccessEffective"];

export type Requirement = { action: keyof NonNullable<AccessEffective["decisions"]> } | { domain: AccessEffective["entries"][number]["domain"]; level: AccessEffective["entries"][number]["level"]; tenant?: boolean; scopes?: readonly AccessEffective["entries"][number]["scope"]["kind"][] };
export const SERVED_CAPABILITIES = [
  "served_work_orders",
  "served_work_plans",
  "served_equipment",
  "served_equipment_import",
  "served_rentals",
  "served_rental_record",
  "served_reporting_kpi",
  "served_work_diary",
  "served_mail_settings",
  "served_notification_center",
  "served_polls",
  "served_notices",
  "served_notice_manage",
  "served_inspection_schedules",
  "served_inspection_rounds",
  "served_sales_manage",
  "served_compliance_evidence",
  "served_compliance_evidence_link",
  "served_compliance_evidence_accept",
  "served_compliance_catalog",
  "served_compliance_catalog_manage",
  "served_consulting_entry",
  "served_consulting",
  "served_consulting_manage",
  "served_evaluation_tasks",
  "documents",
  "analytics_projection",
  "served_integrity_findings",
  "served_integrity_triage",
  "lifecycle_manage",
  "served_location_consent_ledger",
  "restricted_audit_stream",
  "served_evaluation_cycles",
  "served_evaluation_cycle_create",
  "served_calendar",
  "served_benefit_catalog",
  "served_support_desk",
  "served_support_intake",
  "served_support_comment",
] as const;
export type ServedCapability = (typeof SERVED_CAPABILITIES)[number];
export type AccessRequirement = Requirement | { servedCapability: ServedCapability } | { allOf: readonly Requirement[] } | { destinations: readonly AccessRequirement[] };

type GrantRow = AccessEffective["entries"][number];

export function enforcedRows(access: AccessEffective, domain: GrantRow["domain"], level: GrantRow["level"]) {
  // Normalized responses include view; never override a Cedar-refused view row from the same grant.
  return access.entries.filter(e =>
    e.domain === domain && e.enforcement === "ENFORCED" &&
    (e.level === level || level === "view" && ["edit", "approve", "export"].includes(e.level) &&
      !access.entries.some(v => v.domain === domain && v.grant_id === e.grant_id && v.level === "view")),
  );
}

/** The server already Cedar-checked ENFORCED rows; prepared or expired grants never open a form. */
export function accessRefusal(access: AccessEffective, need: AccessRequirement, served: readonly ServedCapability[] = []): "scope_tenant_wide_only" | "access_denied" | "out_of_scope" | null {
  if ("servedCapability" in need) return served.includes(need.servedCapability) ? null : "access_denied";
  // Hubs compose their served destination requirements, never a second list of grants.
  if ("destinations" in need) {
    const refusals = need.destinations.map(requirement => accessRefusal(access, requirement, served));
    // A right held for another place says more than one not held at all: asking for it again would change nothing.
    return refusals.includes(null) ? null : refusals.find(code => code !== "access_denied") ?? "access_denied";
  }
  if ("allOf" in need) return need.allOf.length ? need.allOf.map(requirement => accessRefusal(access, requirement)).find(code => code !== null) ?? null : "access_denied";
  if ("action" in need) return access.decisions?.[need.action] === true ? null : "access_denied";
  if (access.is_ops) return null;
  const { domain, level, tenant, scopes } = need;
  const held = enforcedRows(access, domain, level);
  if (held.some(e => (!tenant || e.scope.kind === "TENANT") && (!scopes || scopes.includes(e.scope.kind)))) return null;
  return held.length ? tenant ? "scope_tenant_wide_only" : "out_of_scope" : "access_denied";
}

/** The places the account's grants count over now, each once; null when one of them (or the ops account) is the whole tenant. */
export function grantScopeNames(access: AccessEffective): string[] | null {
  const live = access.entries.filter(e => e.enforcement === "ENFORCED");
  if (access.is_ops || live.some(e => e.scope.kind === "TENANT")) return null;
  return [...new Set(live.flatMap(e => e.scope.node_name ? [e.scope.node_name] : []))];
}
