// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRoute, lazyRouteComponent, notFound } from "@tanstack/react-router";
import { released, releaseTogglesRead } from "../lib/release-toggles";
import { app, screen, str } from "./app";
import { readRequirement, evidenceVaultAccess, integrityFindingsAccess, locationLedgerAccess, recordLifecycleAccess, restrictedAuditAccess } from "./route-reads";

const audit = createRoute({
  getParentRoute: () => app,
  path: "/audit",
  staticData: { access: readRequirement("/audit"), floorplan: "P-01", pattern: "list-record" },
  component: lazyRouteComponent(screen(() => import("../features/audit/ui/audit-page")), "AuditPage"),
});

const accessLog = createRoute({
  getParentRoute: () => app,
  path: "/audit/access-log",
  staticData: { access: readRequirement("/audit/access-log"), floorplan: "P-01", pattern: "list-record" },
  validateSearch: (s: Record<string, unknown>): { period?: string; view?: "all"; search?: string; actor?: string; action?: string; target_type?: string; from?: string; to?: string } => ({
    period: str(s.period),
    view: s.view === "all" ? "all" : undefined,
    search: str(s.search),
    actor: str(s.actor),
    action: str(s.action),
    target_type: str(s.target_type),
    from: str(s.from),
    to: str(s.to),
  }),
  component: lazyRouteComponent(screen(() => import("../features/access-log/ui/access-log-page")), "AccessLogPage"),
});

const supportAccess = createRoute({
  getParentRoute: () => app,
  path: "/audit/support-access",
  staticData: { access: "signed-in", floorplan: "P-01" },
  validateSearch: (s: Record<string, unknown>): { review?: string } => ({ review: str(s.review) }),
  component: lazyRouteComponent(screen(() => import("../features/support-access/ui/support-access")), "SupportAccess"),
});

const evidence = createRoute({
  getParentRoute: () => app,
  path: "/audit/evidence",
  staticData: { access: evidenceVaultAccess, floorplan: "P-01", pattern: "list-record" },
  component: lazyRouteComponent(screen(() => import("../features/audit/ui/evidence-vault")), "EvidenceVault"),
});

const findings = createRoute({
  getParentRoute: () => app,
  path: "/audit/findings",
  staticData: { access: integrityFindingsAccess, floorplan: "P-03", pattern: "worklist" },
  beforeLoad: async () => {
    await releaseTogglesRead;
    if (!released("integrity-findings")) throw notFound();
  },
  component: lazyRouteComponent(screen(() => import("../features/audit/ui/findings")), "Findings"),
});

const lifecycle = createRoute({
  getParentRoute: () => app,
  path: "/audit/lifecycles/$objectType/$objectId",
  staticData: { access: recordLifecycleAccess, floorplan: "P-02", pattern: "record" },
  component: lazyRouteComponent(screen(() => import("../features/audit/ui/lifecycle-record")), "LifecycleRecord"),
});

const locationConsents = createRoute({
  getParentRoute: () => app,
  path: "/audit/location-consents",
  staticData: { access: locationLedgerAccess, floorplan: "P-01", pattern: "list-record" },
  component: lazyRouteComponent(screen(() => import("../features/audit/ui/location-consents")), "LocationConsents"),
});

const restricted = createRoute({
  getParentRoute: () => app,
  path: "/audit/restricted",
  staticData: { access: restrictedAuditAccess, floorplan: "P-01", pattern: "list-record" },
  component: lazyRouteComponent(screen(() => import("../features/audit/ui/restricted-stream")), "RestrictedStream"),
});

export const auditRoutes = [audit, accessLog, supportAccess, evidence, findings, lifecycle, locationConsents, restricted];
