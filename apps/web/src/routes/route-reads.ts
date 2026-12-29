// SPDX-License-Identifier: LicenseRef-Proprietary
import type { Requirement } from "../reference/authz/domain/access";
import { routeAccess } from "./route-operation-access";
export { alternativeRouteAccess, peopleReadAccess } from "./route-operation-access";
export { alternativeRouteReads, routeReads } from "./route-read-data";

/** Served routes require their own server permission decision before the register reads. */
export const recordLifecycleAccess = { servedCapability: "lifecycle_manage" } as const;
export const restrictedAuditAccess = { servedCapability: "restricted_audit_stream" } as const;
export const benefitsAccess = { servedCapability: "served_benefit_catalog" } as const;
export const locationLedgerAccess = { servedCapability: "served_location_consent_ledger" } as const;
export const integrityFindingsAccess = { servedCapability: "served_integrity_findings" } as const;
export const evidenceVaultAccess = { servedCapability: "documents" } as const;
export const notificationsAccess = { servedCapability: "served_notification_center" } as const;

/** Request inventory for route verification; the browser only needs the admission map. */
export const servedRouteReads = {
  "/audit/lifecycles/$objectType/$objectId": { access: recordLifecycleAccess, reads: ["/api/v1/lifecycles/{objectType}/{objectId}"] },
  "/audit/restricted": { access: restrictedAuditAccess, reads: ["/api/v1/audit-streams/ceo-covert/events", "/api/v1/audit-streams/ceo-covert/access-events"] },
  "/benefits": { access: benefitsAccess, reads: ["/api/v1/benefit-catalog/items"] },
  "/audit/location-consents": { access: locationLedgerAccess, reads: ["/api/v1/location-consents/ledger"] },
  "/audit/findings": { access: integrityFindingsAccess, reads: ["/api/v1/integrity/findings"] },
  "/audit/evidence": { access: evidenceVaultAccess, reads: ["/api/v1/evidence/objects"] },
  "/notifications": { access: notificationsAccess, reads: ["/api/v1/me/notifications"] },
} as const;

export function readRequirement(path: keyof typeof routeAccess): Requirement | { allOf: readonly Requirement[] } | { destinations: readonly Requirement[] } {
  return routeAccess[path];
}
