// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import type { ReactElement } from "react";
import { i18n, loadCatalog, t } from "@console/i18n";
import { Banknote, CalendarDays, FileText, Home, Users } from "lucide-react";
import { ApiError } from "@console/api";
import { cachedQueriesWithPrefix, get, queryPath, read } from "../../lib/query";
import { saeonUniverse } from "../../../../../e2e/mock/saeon";
import { TENANT_NAV, type NavLink } from "../nav";
import { tabIconForHref } from "./tab-icon";
import { canonicalTabTarget, resolveRouteTabMeta, useResolvedTabTitle, useLabeledWorkspaceTabs } from "./tab-titles";

// The month alone, as the app language names it.
const monthName = (month: number) => new Intl.DateTimeFormat(i18n.locale, { month: "long", timeZone: "UTC" }).format(Date.UTC(2026, month - 1, 15));
const october = () => monthName(10);
// The attendance month screen without ?month shows the current business month: November in Korea while it is still October in UTC.
const pinClock = () => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date("2026-10-31T16:00:00Z"));
};
afterEach(() => vi.useRealTimers());

const SAMPLE_LINKS: readonly NavLink[] = [
  { to: "/", label: "shell.link.todo", icon: Home },
  { to: "/people", label: "shell.link.people", icon: Users },
];

beforeAll(async () => {
  await loadCatalog("ko");
  await loadCatalog("en");
});

test("canonicalTabTarget normalizes paths and preserves only view-distinguishing query params", () => {
  expect(canonicalTabTarget("/people/")).toBe("/people");
  expect(canonicalTabTarget("/people//exits/")).toBe("/people/exits");
  expect(canonicalTabTarget("/people", "?sel=emp-1&sort=name&full=1")).toBe("/people");
  expect(canonicalTabTarget("/people", "?view=accounts&sel=acc-1")).toBe("/people?view=accounts");
  expect(canonicalTabTarget("/people", "?placement=unplaced&sort=name")).toBe("/people?placement=unplaced");
  expect(canonicalTabTarget("/people", "?tab=exits&q=park")).toBe("/people?tab=exits");
  expect(canonicalTabTarget("/org", "?tab=entities&sel=ent-1")).toBe("/org?tab=entities");
  expect(canonicalTabTarget("/org", "?tab=changes&filter=history&focus=u1")).toBe("/org?tab=changes&filter=history");
  expect(canonicalTabTarget("/org", "?sel=u1&focus=u1")).toBe("/org");
  expect(canonicalTabTarget("/attendance", "?tab=day&date=2026-11-10")).toBe("/attendance?tab=day");
  expect(canonicalTabTarget("/attendance", "?tab=month&month=2026-11")).toBe("/attendance");
  expect(canonicalTabTarget("/statutory", "?tab=register&site=wp-1")).toBe("/statutory?tab=register");
  expect(canonicalTabTarget("/people/10587", "?tab=events&act=promote")).toBe("/people/10587");
});

test("resolveRouteTabMeta returns distinct sub-route titles in Korean and English", () => {
  pinClock();
  for (const locale of ["ko", "en"] as const) {
    i18n.set(locale);
    const cases: Array<[string, string | undefined, string]> = [
      ["/", undefined, t("shell.link.todo")],
      ["/inbox", undefined, t("shellRoutes.inbox")],
      ["/people", undefined, t("shellRoutes.peopleRoster")],
      ["/people", "?view=accounts", t("shellRoutes.peopleAccounts")],
      ["/people", "?placement=unplaced", t("shellRoutes.peopleUnplaced")],
      ["/people/exits", undefined, t("shellRoutes.peopleExits")],
      ["/people/certificates", undefined, t("shellRoutes.peopleCertificates")],
      ["/people/grid", undefined, t("shellRoutes.peopleGrid")],
      ["/people/appointments", undefined, t("shellRoutes.peopleAppointments")],
      ["/people/new", undefined, t("shellRoutes.peopleNew")],
      ["/people/data-health", undefined, t("shellRoutes.peopleDataHealth")],
      ["/org", undefined, t("shellRoutes.orgChart")],
      ["/org", "?tab=entities", t("shellRoutes.orgEntities")],
      ["/org", "?tab=changes", t("shellRoutes.orgChanges")],
      ["/org", "?tab=changes&filter=history", t("shellRoutes.orgHistory")],
      ["/attendance", undefined, t("shellRoutes.attendanceMonthOf", { month: monthName(11) })],
      ["/attendance", "?tab=close", t("shellRoutes.attendanceClose")],
      ["/attendance", "?tab=month&month=2026-10", t("shellRoutes.attendanceMonthOf", { month: october() })],
      ["/attendance", "?month=2026-10", t("shellRoutes.attendanceMonthOf", { month: october() })],
      ["/attendance", "?month=2026-13", t("shellRoutes.attendanceMonth")],
      ["/payroll/runs/new", undefined, t("shellRoutes.payrollRunNew")],
      ["/access/roles", undefined, t("shellRoutes.accessRoles")],
      ["/access/grants/bulk", undefined, t("shellRoutes.accessGrantsBulk")],
      ["/access/review", undefined, t("accessReview.title")],
      ["/access/check", undefined, t("accessCheck.title")],
      ["/audit", undefined, t("shellRoutes.auditLog")],
      ["/audit/access-log", undefined, t("shellRoutes.auditAccessLog")],
      ["/requests/req-1", undefined, t("shellRoutes.requestDetail")],
      ["/setup/go-live", undefined, t("shellRoutes.setupGoLive")],
      ["/account/privacy", undefined, t("shellRoutes.privacy")],
    ];
    for (const [pathname, searchStr, expected] of cases) {
      const meta = resolveRouteTabMeta({ pathname, searchStr, allLinks: SAMPLE_LINKS, platform: false });
      expect(meta.title, `${locale}:${pathname}${searchStr ?? ""}`).toBe(expected);
      expect(meta.isFallback).toBe(false);
    }
  }
  i18n.set("ko");
});

test("an unmatched tenant path keeps the home title", () => {
  expect(resolveRouteTabMeta({ pathname: "/unknown", allLinks: SAMPLE_LINKS, platform: false }).title).toBe(t("shell.link.home"));
});

test("a retired module's page has no title of its own, as any other page the app does not serve", () => {
  for (const pathname of ["/reports/kpi", "/reports/work-diary", "/notices", "/settings/mail", "/polls", "/support", "/support/request",
    "/work-orders", "/work-plans", "/equipment", "/equipment/import", "/equipment-3r/units", "/equipment-3r/rental-cases", "/inspections",
    "/me/inspections", "/evaluation", "/evaluation/new", "/evaluation/subjects/s1", "/me/evaluations", "/compliance/new",
    "/compliance/evidence/new", "/me/dispatch-offers", "/calendar", "/consulting/engagements/e1"]) {
    expect(resolveRouteTabMeta({ pathname, allLinks: SAMPLE_LINKS, platform: false }).title, pathname).toBe(t("shell.link.home"));
  }
});

function Probe({ pathname, searchStr = "" }: { pathname: string; searchStr?: string }) {
  const resolved = useResolvedTabTitle({ pathname, searchStr, allLinks: SAMPLE_LINKS, platform: false });
  return <output data-fallback={String(resolved.isFallback)}>{resolved.title}</output>;
}

test("useResolvedTabTitle enriches record routes from passive QueryClient cache without fetching", async () => {
  i18n.set("ko");
  const qc = new QueryClient({ defaultOptions: { queries: { enabled: false } } });
  const heroName = saeonUniverse.hero.name;
  const heroNo = saeonUniverse.hero.employeeNumber;
  const peerName = saeonUniverse.rosterWindow[1]!.name;
  const entityName = saeonUniverse.entities[0]!.name;
  const adminName = saeonUniverse.adminActor.name;
  // The document's own title is long; the tab names the kind of document instead.
  const proposalTitle = "Merge the third production team into the second";
  const noticeTitle = "AN-2026-009 Appointment Notice";
  const roleKo = "HR Admin Role";
  try {
    const fallbackHtml = renderToStaticMarkup(
      <QueryClientProvider client={qc}>
        <Probe pathname="/people/emp-1" />
      </QueryClientProvider>,
    );
    expect(fallbackHtml).toContain(`data-fallback="true">${t("shellRoutes.peopleCard")}</output>`);

    await qc.fetchQuery({
      ...get("/api/v1/employees/{id}", { params: { path: { id: "emp-1" } } }),
      queryFn: async () => ({ employee: { id: "emp-1", name: heroName, employee_number: heroNo } }) as never,
    });
    await qc.fetchQuery({
      ...get("/api/v1/hr/exit-cases/{id}", { params: { path: { id: "exit-1" } } }),
      queryFn: async () => ({ id: "exit-1", employee_name: peerName }) as never,
    });
    await qc.fetchQuery({
      ...get("/api/v1/org-changes/{id}", { params: { path: { id: "chg-1" } } }),
      queryFn: async () => ({ id: "chg-1", code: "OC-2026-0418" }) as never,
    });
    await qc.fetchQuery(
      read("/api/v1/approvals/{id}", async () => ({ id: "ap-1", document_no: "OC-2026-0418", title: proposalTitle, source: { key: "org_change", label: t("approvals.source.orgChange") } }), { id: "ap-1" }),
    );
    await qc.fetchQuery({
      ...get("/api/v1/payroll/runs/{id}", { params: { path: { id: "run-1" } } }),
      queryFn: async () => ({ run: { id: "run-1", attribution_month: "2026-10" } }) as never,
    });
    await qc.fetchQuery({
      ...get("/api/v1/legal-entities/{entityId}", { params: { path: { entityId: "ent-1" } } }),
      queryFn: async () => ({ current: { display_name: entityName, name: entityName } }) as never,
    });
    await qc.fetchQuery({
      ...get("/api/v1/hr/certificates/{id}", { params: { path: { id: "cert-1" } } }),
      queryFn: async () => ({ certificate_no: "HR-2026-0119", snapshot: { name: heroName } }) as never,
    });
    await qc.fetchQuery({
      ...get("/api/v1/appointment-notices/{id}", { params: { path: { id: "not-1" } } }),
      queryFn: async () => ({ notice_no: "AN-2026-009", title: noticeTitle }) as never,
    });
    await qc.fetchQuery({
      ...get("/api/v1/access/roles/{roleId}/versions", { params: { path: { roleId: "role-1" } } }),
      queryFn: async () => [{ version: 2, name_ko: roleKo, name_en: "HR Admin" }] as never,
    });
    await qc.fetchQuery({
      ...get("/api/v1/access/people/{id}", { params: { path: { id: "acc-1" } } }),
      queryFn: async () => ({ employee_name: adminName, display_name: adminName }) as never,
    });

    const expectations: Array<[string, string]> = [
      ["/people/emp-1", t("shellRoutes.pair", { primary: heroName, secondary: heroNo })],
      ["/people/emp-1/identifiers", t("shellRoutes.identifiers", { name: heroName })],
      ["/payroll/employees/emp-1", t("shellRoutes.employeePay", { name: heroName })],
      ["/people/exits/exit-1", t("shellRoutes.exitCase", { name: peerName })],
      ["/org/changes/chg-1", t("shellRoutes.orgChange", { code: "OC-2026-0418" })],
      ["/approvals/ap-1", `OC-2026-0418 ${t("approvals.source.orgChange")}`],
      ["/payroll/runs/run-1", t("shellRoutes.payrollRunMonth", { month: october() })],
      ["/org/entities/ent-1", entityName],
      ["/people/certificates/cert-1", t("shellRoutes.pair", { primary: "HR-2026-0119", secondary: heroName })],
      ["/people/notices/not-1", noticeTitle],
      ["/access/roles/role-1", roleKo],
      ["/access/people/acc-1", adminName],
    ];

    for (const [pathname, expectedTitle] of expectations) {
      const html = renderToStaticMarkup(
        <QueryClientProvider client={qc}>
          <Probe pathname={pathname} />
        </QueryClientProvider>,
      );
      expect(html, pathname).toContain(`data-fallback="false">${expectedTitle}</output>`);
    }
  } finally {
    qc.clear();
  }
});

test("the attendance month tab names its month and, once the scope tree is cached, the scope it shows", async () => {
  pinClock();
  i18n.set("ko");
  const qc = new QueryClient({ defaultOptions: { queries: { enabled: false } } });
  const site = saeonUniverse.entities[0]!.workplaces[0]!;
  const team = site.departments[0]!;
  const monthTitle = t("shellRoutes.attendanceMonthOf", { month: october() });
  const title = (searchStr: string) => renderToStaticMarkup(
    <QueryClientProvider client={qc}>
      <Probe pathname="/attendance" searchStr={searchStr} />
    </QueryClientProvider>,
  );
  try {
    expect(title("?month=2026-10&unit=team-1")).toContain(`data-fallback="false">${monthTitle}</output>`);
    await qc.fetchQuery({
      ...get("/api/v1/attendance/schedule/tree", { params: { query: {} } }),
      queryFn: async () => ({ nodes: [{ id: "wp-1", kind: "WORKPLACE", name: site.name }, { id: "team-1", kind: "DEPARTMENT", name: team }] }) as never,
    });
    expect(title("?tab=month&month=2026-10&unit=team-1")).toContain(`>${t("shellRoutes.pair", { primary: monthTitle, secondary: team })}</output>`);
    expect(title("?month=2026-10&wp=wp-1")).toContain(`>${t("shellRoutes.pair", { primary: monthTitle, secondary: site.name })}</output>`);
    expect(title("?wp=wp-1&unit=team-1")).toContain(`>${t("shellRoutes.pair", { primary: t("shellRoutes.attendanceMonthOf", { month: monthName(11) }), secondary: team })}</output>`);
    expect(title("?month=2026-10&unit=gone")).toContain(`data-fallback="false">${monthTitle}</output>`);
    expect(title("?tab=day&unit=team-1")).toContain(`>${t("shellRoutes.attendanceDay")}</output>`);
  } finally {
    qc.clear();
  }
});

test("record tabs for an approval, the attendance month and payroll carry their own icons", () => {
  const links = TENANT_NAV.flatMap(hub => hub.links);
  const icon = (href: string) => (tabIconForHref(href, links) as ReactElement).type;
  expect(icon("/approvals/ap-1")).toBe(FileText);
  expect(icon("/attendance?tab=month&month=2026-10")).toBe(CalendarDays);
  expect(icon("/payroll")).toBe(Banknote);
  expect(icon("/payroll/runs/run-1")).toBe(Banknote);
  // The queue keeps its module icon; only a document tab reads as a document.
  expect(icon("/approvals")).not.toBe(FileText);
});

test.each([403, 404])("active and background record tabs discard retained names after HTTP %i and recover on success", async status => {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const path = "/people/emp-1";
  const record = get("/api/v1/employees/{id}", { params: { path: { id: "emp-1" } } });
  const person = { employee: { id: "emp-1", name: "Restricted name", employee_number: "123" } };
  const tabs = [{ href: path, label: "Old explicit label" }];
  function Titles() {
    const open = useLabeledWorkspaceTabs(tabs);
    return <><Probe pathname={path} /><span>{open[0]?.label}</span></>;
  }
  const html = () => renderToStaticMarkup(<QueryClientProvider client={client}><Titles /></QueryClientProvider>);
  try {
    await client.fetchQuery({ ...record, queryFn: async () => person as never });
    expect(html().match(/Restricted name/g)).toHaveLength(2);
    await expect(client.fetchQuery({ ...record, staleTime: 0, queryFn: async () => { throw new ApiError(status, "forbidden", ""); } })).rejects.toThrow();
    expect(cachedQueriesWithPrefix(client, queryPath(record)).map(query => query.state.data)).toEqual([person]);
    const refused = html();
    expect(refused).not.toContain("Restricted name");
    expect(refused).not.toContain("Old explicit label");
    expect(refused).toContain(`data-fallback="false">${t("shellRoutes.peopleCard")}`);
    await client.fetchQuery({ ...record, queryFn: async () => person as never });
    expect(html().match(/Restricted name/g)).toHaveLength(2);
  } finally {
    client.clear();
  }
});
