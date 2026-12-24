// SPDX-License-Identifier: LicenseRef-Proprietary
import { Banknote, Bell, Briefcase, Building, Building2, ClipboardCheck, Clock, FileText, Home, KeyRound, ScrollText, Settings, ShieldCheck, Users, type LucideIcon } from "lucide-react";
import type { StaticDataRouteOption } from "@tanstack/react-router";
import type { MessageId } from "@console/i18n";
import type { AllPaths } from "@console/api/pending";
import type { AccessEffective } from "../reference/authz/api";
import { accessRefusal, type ServedCapability } from "../reference/authz/domain/access";
import { released } from "../lib/release-toggles";
import { SETTINGS_NAV_VIEWS } from "./settings-views";
import { APPROVALS_MODULE, moduleReady, PAYROLL_MODULE } from "../reference/onboarding/domain/modules";

type Modules = AllPaths["/api/v1/onboarding/modules"]["get"]["responses"][200]["content"]["application/json"];
type NavCountKey = "inbox" | "approvals";
export type NavLink = { to: string; label: MessageId; icon: LucideIcon; countKey?: NavCountKey; module?: Modules[number]["key"]; requireReadiness?: boolean; supportApproval?: boolean; setupOnly?: boolean; beforeGoLive?: boolean; release?: string; views?: readonly { to: string }[]; locked?: string };
export type NavHub = { hub: MessageId; links: readonly NavLink[] };
type Routes = Readonly<Record<string, { options: { staticData?: StaticDataRouteOption } }>>;
// null preserves an unanswered modules read across reloads without treating it as ready.
type NavContext = { served?: readonly ServedCapability[]; releases?: ReadonlySet<string>; evidenceVault?: boolean; findings?: boolean; consents?: boolean; pathname: string; phase?: string; setupTargets?: readonly string[]; modules?: Modules | null };

// One entry table; future destinations appear only when their route is served.
export const TENANT_NAV: readonly NavHub[] = [
  { hub: "shell.hub.work", links: [
    { to: "/", label: "shell.link.todo", icon: Home, countKey: "inbox", views: [{ to: "/inbox" }, { to: "/people/requests" }] },
    { to: "/people", label: "shell.link.people", icon: Users, module: "people", views: [{ to: "/team" }] },
    { to: "/org", label: "shell.link.org", icon: Building2, module: "org" },
    { to: "/attendance", label: "shell.link.attendance", icon: Clock, module: "attendance", beforeGoLive: true },
    { to: "/payroll", label: "shell.link.payroll", icon: Banknote, module: PAYROLL_MODULE, requireReadiness: true },
    { to: "/approvals", label: "shell.link.approvals", icon: ClipboardCheck, countKey: "approvals", module: APPROVALS_MODULE, requireReadiness: true },
    { to: "/statutory", label: "shell.link.statutory", icon: ScrollText, module: "statutory" },
    { to: "/people/appointments", label: "shell.link.appointments", icon: Briefcase, module: "people" },
    { to: "/people/certificates", label: "shell.link.certificates", icon: FileText, module: "people" },
    { to: "/notifications", label: "notificationCenter.title", icon: Bell, release: "notification-center" },
    { to: "/access", label: "shell.link.access", icon: KeyRound, module: "access", setupOnly: true },
    { to: "/settings", label: "shell.link.settings", icon: Settings, supportApproval: true, views: SETTINGS_NAV_VIEWS },
  ] },
];
export const PLATFORM_NAV: readonly NavHub[] = [{ hub: "shell.hub.platform", links: [{ to: "/platform", label: "shell.link.tenants", icon: Building }] }];

/** Served destinations use their own requirement; readiness remains a server fact. */
export function tenantNav(access: AccessEffective | undefined, routes: Routes, supportApproval = false,
  { phase, setupTargets, modules, evidenceVault, findings, consents, served, releases }: NavContext = { pathname: "/" }) {
  const expand = (link: NavLink): readonly NavLink[] => {
    if (link.setupOnly && phase !== "SETUP") return [];
    if (link.release && !releases?.has(link.release)) return [];
    const hasPrimary = !!routes[link.to];
    const isSettings = link.to === "/settings";
    const auditFallback = isSettings && link.supportApproval && supportApproval && routes["/audit/support-access"];
    const vaultFallback = isSettings && evidenceVault && routes["/audit/evidence"];
    const findingsFallback = isSettings && findings && released("integrity-findings") && routes["/audit/findings"];
    const consentsFallback = isSettings && consents && routes["/audit/location-consents"];
    if (!hasPrimary && !auditFallback && !vaultFallback && !findingsFallback && !consentsFallback) return [];
    if (link.to === "/") return [link];
    if (!access) return [];
    if (link.requireReadiness && !modules) return [];
    // An entry whose module the server says is not ready yet, with what unblocks it, stands locked in its place (`locked`:
    // that reason, never a destination), so it opens there later without moving the links after it. In setup only an entry
    // its module opens before go-live does: setup's other entries follow its checklist.
    const locked = phase !== "SETUP" || link.beforeGoLive ? modules?.find(m => m.key === link.module && !m.ready)?.unblock ?? undefined : undefined;
    if (!locked && modules !== undefined && link.module && !moduleReady(modules, link.module)) return [];
    if (phase === "SETUP") {
      // Keep setup's safe destinations if the checklist is unavailable; readiness can narrow them further.
      const targets = setupTargets ?? ["/org", "/people", "/access"];
      // A module configured before go-live joins them only on the server's explicit readiness, never an unanswered read.
      const configurable = link.beforeGoLive && link.module && moduleReady(modules, link.module);
      if (!configurable && !locked && !targets.some(to => to === link.to || to.startsWith(link.to + "/"))) return [];
    }
    const need = routes[link.to]?.options.staticData?.access;
    const allowedPrimary = hasPrimary && (need === "signed-in" || !!need && accessRefusal(access, need, served) === null);
    if (allowedPrimary) return [locked ? { ...link, locked } : link];
    if (auditFallback) return [{ ...link, to: "/audit/support-access", label: "shell.link.audit", icon: ShieldCheck, views: undefined }];
    if (vaultFallback) return [{ ...link, to: "/audit/evidence", label: "shell.link.audit", icon: ShieldCheck, views: undefined }];
    if (findingsFallback) return [{ ...link, to: "/audit/findings", label: "shell.link.audit", icon: ShieldCheck, views: undefined }];
    if (consentsFallback) return [{ ...link, to: "/audit/location-consents", label: "shell.link.audit", icon: ShieldCheck, views: undefined }];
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
 * Views use their entry's destination even while their URLs remain under another module,
 * unless the bar has an entry of its own as deep (setup's Access entry over Settings' view of it).
 */
export function activeLink(pathname: string, links: readonly Pick<NavLink, "to" | "views">[]): string | undefined {
  const sits = (to: string) => pathname === to || pathname.startsWith(to + "/");
  const own = links.filter(l => l.to !== "/" && sits(l.to)).sort((a, b) => b.to.length - a.to.length)[0];
  const owner = links.find(link => link.views?.some(view => sits(view.to) && view.to.length > (own?.to.length ?? 0)));
  return owner?.to ?? own?.to;
}
