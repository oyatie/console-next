// SPDX-License-Identifier: LicenseRef-Proprietary
import { Building, Building2, ClipboardCheck, Clock, FileText, Home, KeyRound, ListChecks, ScrollText, Settings, ShieldCheck, Users, UsersRound, Wallet, type LucideIcon } from "lucide-react";
import type { StaticDataRouteOption } from "@tanstack/react-router";
import type { MessageId } from "@console/i18n";
import type { AllPaths } from "@console/api/pending";
import type { AccessEffective } from "../reference/authz/api";
import { accessRefusal, type ServedCapability } from "../reference/authz/domain/access";
import { SETTINGS_VIEWS } from "./settings-views";
import { APPROVALS_MODULE, moduleReady, PAYROLL_MODULE } from "../reference/onboarding/domain/modules";

type Modules = AllPaths["/api/v1/onboarding/modules"]["get"]["responses"][200]["content"]["application/json"];
type NavCountKey = "inbox" | "approvals";
export type AppCategory = "operations" | "business" | "workspace";
export type NavLink = {
  to: string;
  label: MessageId;
  icon: LucideIcon;
  countKey?: NavCountKey;
  module?: Modules[number]["key"];
  requireReadiness?: boolean;
  supportApproval?: boolean;
  views?: readonly { to: string }[];
  /** Vertical or add-on module group shown in the Apps launcher rather than inline on the core pillar bar. */
  appGroup?: AppCategory;
};
export type NavHub = { hub: MessageId; links: readonly NavLink[] };
type Routes = Readonly<Record<string, { options: { staticData?: StaticDataRouteOption } }>>;
// null preserves an unanswered modules read across reloads without treating it as ready.
type NavContext = { served?: readonly ServedCapability[]; evidenceVault?: boolean; findings?: boolean; payrollOutlook?: boolean; consents?: boolean; pathname: string; phase?: string; setupTargets?: readonly string[]; modules?: Modules | null };

const REQUESTS: NavLink = { to: "/people/requests", label: "shell.link.requests", icon: ListChecks };
// One entry table; future destinations appear only when their route is served.
export const TENANT_NAV: readonly NavHub[] = [
  { hub: "shell.hub.work", links: [
    { to: "/", label: "shell.link.todo", icon: Home, countKey: "inbox" },
    // Keep own requests reachable until the inbox page includes the requester's tab.
    REQUESTS,
    { to: "/reports/kpi", label: "reports.kpi", icon: ClipboardCheck, appGroup: "business" },
    { to: "/reports/work-diary", label: "reports.diary", icon: FileText, appGroup: "business" },
    { to: "/notices", label: "bulletin.title", icon: ClipboardCheck, appGroup: "workspace" },
    { to: "/notifications", label: "notificationCenter.title", icon: ClipboardCheck, appGroup: "workspace" },
    { to: "/polls", label: "polls.title", icon: ClipboardCheck, appGroup: "workspace" },
    { to: "/support", label: "desk.title", icon: ClipboardCheck, appGroup: "business" },
    { to: "/support/request", label: "desk.intake", icon: ClipboardCheck, appGroup: "business" },
    { to: "/work-orders", label: "workOps.orders", icon: ClipboardCheck, appGroup: "operations" },
    { to: "/work-plans", label: "workOps.plans", icon: FileText, appGroup: "operations" },
    { to: "/equipment", label: "equipment.register", icon: ClipboardCheck, appGroup: "operations" },
    { to: "/equipment/import", label: "equipment.import", icon: FileText, appGroup: "operations" },
    { to: "/equipment-3r/units", label: "equipment.units", icon: Building, appGroup: "operations" },
    { to: "/equipment-3r/rental-cases", label: "equipment.cases", icon: FileText, appGroup: "operations" },
    { to: "/inspections", label: "inspection.title", icon: ClipboardCheck, appGroup: "operations" },
    { to: "/me/inspections", label: "inspection.mine", icon: ClipboardCheck, appGroup: "operations" },
    { to: "/sales/listings", label: "sales.listings", icon: Building, appGroup: "business" },
    { to: "/sales/inquiries", label: "sales.inquiries", icon: ClipboardCheck, appGroup: "business" },
  ] },
  { hub: "shell.hub.approvals", links: [
    { to: "/approvals", label: "shell.link.approvals", icon: ClipboardCheck, countKey: "approvals", module: APPROVALS_MODULE, requireReadiness: true },
  ] },
  { hub: "shell.hub.people", links: [
    { to: "/org", label: "shell.link.org", icon: Building2, module: "org" },
    { to: "/team", label: "shell.link.team", icon: UsersRound, module: "people" },
    { to: "/people", label: "shell.link.people", icon: Users, module: "people" },
    { to: "/consulting", label: "consulting.title", icon: ClipboardCheck, appGroup: "business" },
    { to: "/evaluation", label: "evaluation.title", icon: ClipboardCheck, appGroup: "workspace" },
    { to: "/attendance", label: "shell.link.attendance", icon: Clock, module: "attendance" },
    { to: "/payroll", label: "shell.link.payroll", icon: Wallet, module: PAYROLL_MODULE, requireReadiness: true },
    { to: "/statutory", label: "shell.link.statutory", icon: ScrollText, module: "statutory" },
  ] },
  { hub: "shell.hub.admin", links: [
    { to: "/compliance/evidence", label: "compliance.evidence", icon: ClipboardCheck, appGroup: "workspace" },
    { to: "/compliance", label: "compliance.title", icon: ClipboardCheck, appGroup: "workspace" },
    { to: "/access", label: "shell.link.access", icon: KeyRound, module: "access" },
    { to: "/audit", label: "shell.link.audit", icon: ShieldCheck, supportApproval: true },
    { to: "/settings/mail", label: "mailSettings.title", icon: Settings, appGroup: "workspace" },
    { to: "/settings", label: "shell.link.settings", icon: Settings, views: SETTINGS_VIEWS },
  ] },
];

/** Split served tenant links into core platform pillars and entitlement-gated vertical apps. */
export function partitionNavLinks(links: readonly NavLink[]): { core: NavLink[]; apps: NavLink[] } {
  const core: NavLink[] = [];
  const apps: NavLink[] = [];
  for (const link of links) {
    if (link.appGroup) apps.push(link);
    else core.push(link);
  }
  return { core, apps };
}
export const PLATFORM_NAV: readonly NavHub[] = [{ hub: "shell.hub.platform", links: [{ to: "/platform", label: "shell.link.tenants", icon: Building }] }];

/** Served destinations use their own requirement; readiness remains a server fact. */
export function tenantNav(access: AccessEffective | undefined, routes: Routes, supportApproval = false,
  { phase, setupTargets, modules, evidenceVault, findings, payrollOutlook, consents, served }: NavContext = { pathname: "/" }) {
  const expand = (link: NavLink): readonly NavLink[] => {
    const hasPrimary = !!routes[link.to];
    const auditFallback = link.to === "/audit" && link.supportApproval && supportApproval && routes["/audit/support-access"];
    const vaultFallback = link.to === "/audit" && evidenceVault && routes["/audit/evidence"];
    const outlookFallback = link.to === "/payroll" && payrollOutlook && routes["/payroll/outlook"];
    const findingsFallback = link.to === "/audit" && findings && routes["/audit/findings"];
    const consentsFallback = link.to === "/audit" && consents && routes["/audit/location-consents"];
    if (!hasPrimary && !auditFallback && !vaultFallback && !findingsFallback && !consentsFallback && !outlookFallback) return [];
    if (link.to === "/") return [link];
    if (!access) return [];
    if (link.requireReadiness && !modules) return [];
    if (modules !== undefined && link.module && !moduleReady(modules, link.module)) return [];
    if (phase === "SETUP") {
      // Keep S1's safe destinations if the checklist is unavailable; readiness can narrow them further.
      const targets = setupTargets ?? ["/org", "/people", "/access"];
      if (!targets.some(to => to === link.to || to.startsWith(link.to + "/"))) return [];
    }
    const need = routes[link.to]?.options.staticData?.access;
    const allowedPrimary = hasPrimary && (need === "signed-in" || !!need && accessRefusal(access, need, served) === null);
    if (allowedPrimary) return [link];
    const creation = link.to === "/evaluation" ? { to: "/evaluation/new", label: "evaluation.create" as const }
      : link.to === "/compliance" ? { to: "/compliance/new", label: "compliance.create" as const } : undefined;
    const create = creation && routes[creation.to]?.options.staticData?.access;
    if (creation && create && create !== "signed-in" && accessRefusal(access, create, served) === null) return [{ ...link, ...creation }];
    if (auditFallback) return [{ ...link, to: "/audit/support-access" }];
    if (vaultFallback) return [{ ...link, to: "/audit/evidence" }];
    if (outlookFallback) return [{ ...link, to: "/payroll/outlook" }];
    if (findingsFallback) return [{ ...link, to: "/audit/findings" }];
    if (consentsFallback) return [{ ...link, to: "/audit/location-consents" }];
    return [];
  };
  return TENANT_NAV.map(g => ({ ...g, links: g.links.flatMap(expand) })).filter(g => g.links.length);
}

/**
 * The tenant's name and whether the reader is linked to an employee draw the bar beside the menu (its brand, My desk),
 * so a fault draws both. Only that bit is kept, never the status the server answered.
 */
type RailAnswer = { access: AccessEffective; supportApproval: boolean; context: NavContext; tenantName?: string; linked?: boolean };

/** Only presentation is remembered: RouteGuard always reads the current server decision. */
export function rememberedRail(key: string | null): RailAnswer | undefined {
  try {
    const data: RailAnswer | null = JSON.parse(key ? localStorage.getItem(key) ?? "null" : "null");
    return data && typeof data.access?.is_ops === "boolean" && Array.isArray(data.access.entries) &&
      (data.tenantName === undefined || typeof data.tenantName === "string") && (data.linked === undefined || typeof data.linked === "boolean") &&
      data.access.entries.every(e => e && typeof e.domain === "string" && typeof e.level === "string" && typeof e.scope?.kind === "string") &&
      typeof data.supportApproval === "boolean" && data.context && typeof data.context.pathname === "string" &&
      (data.context.setupTargets === undefined || Array.isArray(data.context.setupTargets) && data.context.setupTargets.every(to => typeof to === "string")) &&
      (data.context.modules == null || Array.isArray(data.context.modules) && data.context.modules.every(m => m && typeof m.key === "string" && typeof m.ready === "boolean")) ? data : undefined;
  } catch { return undefined; }
}

/**
 * The one link to light up for `pathname`: the deepest link the path sits under.
 * Views use their entry's destination even while their URLs remain under another module.
 */
export function activeLink(pathname: string, links: readonly Pick<NavLink, "to" | "views">[]): string | undefined {
  const owner = links.find(link => link.views?.some(view => pathname === view.to || pathname.startsWith(view.to + "/")));
  if (owner) return owner.to;
  const under = links.filter((l) => l.to !== "/" && (pathname === l.to || pathname.startsWith(l.to + "/")));
  return under.sort((a, b) => b.to.length - a.to.length)[0]?.to;
}
