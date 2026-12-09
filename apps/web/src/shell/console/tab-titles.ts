// SPDX-License-Identifier: LicenseRef-Proprietary
import { useMemo, useSyncExternalStore } from "react";
import { i18n, t, type MessageId } from "@console/i18n";
import { todayKst } from "../../lib/pure/today";
import { unavailableRecord, useCachedRecordData, useCachedRecordSnapshot } from "../../lib/react/cached-record";
import { activeLink, type NavLink } from "../nav";
import { canonicalViewTarget, normalizeAppPath, splitHref } from "./tab-href";
import { formatRecordTitle, monthOnly, resolveDynamicRouteMeta, type RouteTabMeta } from "./tab-record-format";

/** Canonicalizes `pathname` + `searchStr`, keeping only view-distinguishing query params on multi-view routes. */
export function canonicalTabTarget(pathname: string, searchStr = ""): string {
  const path = normalizeAppPath(pathname);
  if (!searchStr) return path;
  const qs = searchStr.startsWith("?") ? searchStr : `?${searchStr}`;
  return canonicalViewTarget(`${path}${qs}`);
}

const STATIC_ROUTES: Readonly<Record<string, MessageId>> = {
  "/reports/kpi": "reports.kpi",
  "/reports/work-diary": "reports.diary",
  "/inbox": "shellRoutes.inbox",
  "/leave": "leave.title",
  "/payslips": "shell.title.payslip",
  "/me/attendance": "shell.link.meAttendance",
  "/notices": "bulletin.title",
  "/settings/mail": "mailSettings.title",
  "/notifications": "notificationCenter.title",
  "/polls": "polls.title",
  "/support": "desk.title",
  "/support/request": "desk.intake",
  "/work-orders": "workOps.orders",
  "/work-plans": "workOps.plans",
  "/equipment": "equipment.register",
  "/equipment/import": "equipment.import",
  "/equipment-3r/units": "equipment.units",
  "/equipment-3r/rental-cases": "equipment.cases",
  "/inspections": "inspection.title",
  "/me/inspections": "inspection.mine",
  "/evaluation": "evaluation.title",
  "/compliance/evidence/new": "compliance.propose",
  "/compliance/new": "compliance.create",
  "/evaluation/new": "evaluation.create",
  "/me/evaluations": "me.evaluation.title",
  "/me/desk": "shell.link.meDesk",
  "/me/dispatch-offers": "shellRoutes.dispatchOffers",
  "/team": "shell.link.team",
  "/account": "shell.profile",
  "/account/location": "shellRoutes.locationConsent",
  "/account/privacy": "shellRoutes.privacy",
  "/requests": "shellRoutes.requests",
  "/approvals": "shell.link.approvals",
  "/approvals/new": "shellRoutes.approvalNew",
  "/org/changes": "shellRoutes.orgChanges",
  "/org/history": "shellRoutes.orgHistory",
  "/org/entities": "shellRoutes.orgEntities",
  "/org/move": "shellRoutes.orgMove",
  "/org/paste": "shellRoutes.orgPaste",
  "/org/import": "shellRoutes.orgImport",
  "/org/workplaces/edit": "shellRoutes.orgWorkplacesEdit",
  "/org/entities/new": "shellRoutes.entityNew",
  "/org/entities/bulk": "shellRoutes.entityBulk",
  "/setup/go-live": "shellRoutes.setupGoLive",
  "/people/new": "shellRoutes.peopleNew",
  "/people/import": "shellRoutes.peopleImport",
  "/people/unplaced": "shellRoutes.peopleUnplaced",
  "/people/data-health": "shellRoutes.peopleDataHealth",
  "/people/grid": "shellRoutes.peopleGrid",
  "/people/bulk": "shellRoutes.peopleBulk",
  "/people/appointments": "shellRoutes.peopleAppointments",
  "/people/run": "shellRoutes.peopleRun",
  "/people/renew": "shellRoutes.peopleRenew",
  "/people/notices": "shellRoutes.peopleNotices",
  "/people/notices/new": "shellRoutes.peopleNoticeNew",
  "/people/certificates": "shellRoutes.peopleCertificates",
  "/people/exits": "shellRoutes.peopleExits",
  "/people/period-locks": "shellRoutes.peoplePeriodLocks",
  "/people/roster-fields": "shellRoutes.peopleRosterFields",
  "/people/job-titles": "shellRoutes.peopleJobTitles",
  "/people/numbering": "shellRoutes.peopleNumbering",
  "/people/requests": "shell.link.requests",
  "/payroll": "shell.link.payroll",
  "/payroll/runs/new": "shellRoutes.payrollRunNew",
  "/payroll/setup": "shellRoutes.payrollSetup",
  "/payroll/reference": "shellRoutes.payrollReference",
  "/access": "shellRoutes.accessRoles",
  "/access/roles": "shellRoutes.accessRoles",
  "/access/roles/new": "shellRoutes.accessRoleNew",
  "/access/grants": "shellRoutes.accessGrants",
  "/access/grants/bulk": "shellRoutes.accessGrantsBulk",
  "/access/ready": "shellRoutes.accessReady",
  "/access/review": "accessReview.title",
  "/access/check": "accessCheck.title",
  "/audit/restricted": "audit.restricted.title",
  "/audit/location-consents": "audit.consents.title",
  "/calendar": "internalCalendar.title",
  "/benefits": "benefits.title",
  "/audit/findings": "audit.findings.title",
  "/audit/evidence": "audit.vault.title",
  "/audit": "shellRoutes.auditLog",
  "/audit/support-access": "shellRoutes.auditSupport",
  "/audit/access-log": "shellRoutes.auditAccessLog",
  "/settings": "shell.link.settings",
  "/settings/company-domain": "shellRoutes.companyDomain",
  "/platform": "shell.link.tenants",
};

/** The attendance month tab names its month (the current one without ?month, as the screen shows), and its cached scope. */
function attendanceMonthMeta(params: URLSearchParams): RouteTabMeta {
  const month = monthOnly(params.get("month") ?? todayKst().slice(0, 7));
  const node = params.get("unit") ?? params.get("wp");
  return {
    title: month ? t("shellRoutes.attendanceMonthOf", { month }) : t("shellRoutes.attendanceMonth"),
    isFallback: false,
    recordSpec: node ? { kind: "attendanceScope", path: "/api/v1/attendance/schedule/tree", match: () => true, node } : null,
  };
}

function resolveQueryViewTitle(path: string, searchStr: string): string | RouteTabMeta | null {
  const params = new URLSearchParams(searchStr.startsWith("?") ? searchStr.slice(1) : searchStr);
  if (path === "/org") {
    const tab = params.get("tab");
    if (tab === "entities") return t("shellRoutes.orgEntities");
    if (tab === "changes") {
      return params.get("filter") === "history" ? t("shellRoutes.orgHistory") : t("shellRoutes.orgChanges");
    }
    return t("shellRoutes.orgChart");
  }
  if (path === "/people") {
    if (params.get("view") === "accounts") return t("shellRoutes.peopleAccounts");
    if (params.get("placement") === "unplaced") return t("shellRoutes.peopleUnplaced");
    const tab = params.get("tab");
    if (tab === "exits") return t("shellRoutes.peopleExits");
    if (tab === "appointments") return t("shellRoutes.peopleBulk");
    return t("shellRoutes.peopleRoster");
  }
  if (path === "/attendance") {
    const tab = params.get("tab");
    if (tab === "day") return t("shellRoutes.attendanceDay");
    if (tab === "schedule") return t("shellRoutes.attendanceSchedule");
    if (tab === "overtime" || tab === "week") return t("shellRoutes.attendanceOvertime");
    if (tab === "issues") return t("shellRoutes.attendanceIssues");
    if (tab === "close") return t("shellRoutes.attendanceClose");
    if (tab === "import") return t("shellRoutes.attendanceImport");
    return attendanceMonthMeta(params);
  }
  if (path === "/statutory") {
    return t("shell.link.statutory");
  }
  return null;
}

export function resolveRouteTabMeta({
  pathname,
  searchStr = "",
  allLinks,
  platform,
  locale: _locale,
}: {
  pathname: string;
  searchStr?: string;
  allLinks: readonly NavLink[];
  platform: boolean;
  locale?: string;
}): RouteTabMeta {
  const path = normalizeAppPath(pathname);
  if (/^\/audit\/lifecycles\/[^/]+\/[^/]+$/.test(path)) return { title: t("audit.lifecycle.title"), isFallback: false, recordSpec: null };
  if (path === "/") {
    return { title: platform ? t("shell.link.tenants") : t("shell.link.todo"), isFallback: false, recordSpec: null };
  }
  const viewTitle = resolveQueryViewTitle(path, searchStr);
  if (viewTitle) return typeof viewTitle === "string" ? { title: viewTitle, isFallback: false, recordSpec: null } : viewTitle;
  if (/^\/evaluation\/subjects\/[^/]+$/.test(path)) return { title: t("me.evaluation.title"), isFallback: false, recordSpec: null };
  const exact = STATIC_ROUTES[path];
  if (exact) return { title: t(exact), isFallback: false, recordSpec: null };
  const dynamic = resolveDynamicRouteMeta(path);
  if (dynamic) return dynamic;
  const matchedTo = activeLink(path, allLinks);
  const matched = matchedTo ? allLinks.find(link => link.to === matchedTo) : undefined;
  if (matched) return { title: t(matched.label), isFallback: false, recordSpec: null };
  return { title: platform ? t("shell.link.tenants") : t("shell.link.home"), isFallback: false, recordSpec: null };
}

/** A record label can outlive its screen in tabs, but its data stays in the query cache. */
export function recordTabMeta(href: string, locale?: string): RouteTabMeta | null {
  const { path, search } = splitHref(href);
  const meta = resolveRouteTabMeta({ pathname: path, searchStr: search, platform: false, allLinks: [], locale });
  if (meta.recordSpec) return meta;
  // An inbox link can also carry its item's private label into a route with no cached title source.
  const selection = new URLSearchParams(search);
  const recordLink = !STATIC_ROUTES[path] && resolveDynamicRouteMeta(path);
  return recordLink || ["sel", "review", "event", "correction"].some(key => selection.has(key)) ? meta : null;
}

function namedTab(meta: RouteTabMeta, cached: unknown, locale: string) {
  if (!meta.recordSpec || cached === undefined || cached === unavailableRecord) return null;
  const name = formatRecordTitle(meta.recordSpec, cached, locale);
  return name && meta.recordSpec.node ? t("shellRoutes.pair", { primary: meta.title, secondary: name }) : name;
}

/** Inactive tabs also respond to cache changes and never borrow a persisted record name. */
export function useLabeledWorkspaceTabs<T extends { href: string; label: string }>(tabs: readonly T[]): T[] {
  const locale = useSyncExternalStore(i18n.subscribe, () => i18n.locale, () => i18n.locale);
  const metas = useMemo(() => tabs.map(tab => recordTabMeta(tab.href, locale)), [tabs, locale]);
  const labels = useCachedRecordSnapshot(metas.map(meta => meta?.recordSpec ?? null), read =>
    JSON.stringify(tabs.map((tab, i) => {
      const meta = metas[i];
      if (!meta) return tab.label;
      return meta.recordSpec ? namedTab(meta, read(meta.recordSpec), locale) ?? meta.title : meta.title;
    })),
  );
  return useMemo(() => {
    const titles: string[] = JSON.parse(labels);
    return tabs.map((tab, i) => ({ ...tab, label: titles[i] ?? tab.label }));
  }, [tabs, labels]);
}

export function useResolvedTabTitle({
  pathname,
  searchStr = "",
  allLinks,
  platform,
}: {
  pathname: string;
  searchStr?: string;
  allLinks: readonly NavLink[];
  platform: boolean;
}): { title: string; genericTitle: string; isFallback: boolean; tabTarget: string } {
  const locale = useSyncExternalStore(i18n.subscribe, () => i18n.locale, () => i18n.locale);
  const tabTarget = useMemo(() => canonicalTabTarget(pathname, searchStr), [pathname, searchStr]);
  const meta = useMemo(
    () => resolveRouteTabMeta({ pathname, searchStr, allLinks, platform, locale }),
    [pathname, searchStr, allLinks, platform, locale],
  );
  const cached = useCachedRecordData(meta.recordSpec);
  const title = namedTab(meta, cached, locale);
  return {
    title: title ?? meta.title,
    genericTitle: meta.title,
    isFallback: !title && cached !== unavailableRecord && meta.isFallback,
    tabTarget,
  };
}
