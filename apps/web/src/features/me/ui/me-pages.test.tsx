// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { afterAll, beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtMinutes, fmtMonth, fmtWeekday } from "@console/i18n/format";
import { readFailureText } from "../../../lib/refusal";
import { ApiError } from "../../../reference/authz/api";
import type { OwnDay } from "../domain/own-month";
import { MeAttendancePage } from "./me-attendance-page";
import { MeDeskPage } from "./me-desk-page";

const state = vi.hoisted(() => ({
  search: {} as { month?: string; view?: "overview" | "attendance" | "requests" | "documents" },
  uncounted: 0,
  days: [] as unknown[],
  month403: false,
  records403: false,
  consoleClockOut: true,
  selfClockReleased: true,
  employeeLinkStatus: "LINKED" as "LINKED" | "UNLINKED",
  meFails: false,
  experience: "console" as "console" | "baseline",
  enabled: {} as Record<string, unknown>,
  pending: [] as string[],
  leaveDays: "9.500000",
  payslips: { items: [] as { id: string; title: string; created_at: string; payslip_meta?: { attribution_month: string; period_end: string } }[], next_cursor: null as string | null },
}));

vi.mock("@tanstack/react-router", () => ({
  getRouteApi: () => ({ useSearch: () => state.search, useNavigate: () => vi.fn() }),
  Link: ({ children, to }: { children: ReactNode; to: string }) => <span data-link={to}>{children}</span>,
}));

vi.mock("../../../lib/release-toggles", () => ({ useReleaseToggle: (name: string) => name === "attendance-self-clock" && state.selfClockReleased, useReleaseTogglesReady: () => true }));

vi.mock("../../../experience/dom", () => ({
  useActiveExperienceId: () => state.experience,
}));

vi.mock("@tanstack/react-query", async original => {
  const actual = await original<typeof import("@tanstack/react-query")>();
  return {
    ...actual,
    useQuery: (opts: Record<string, unknown>) => {
      const first = Object.values(opts).find(Array.isArray);
      const path = String(first?.[0] ?? "");
      state.enabled[path] = opts.enabled;
      if (opts.enabled === false) return { isPending: false, error: null, data: undefined, refetch: vi.fn() };
      if (state.pending.some(held => path.includes(held))) return { isPending: true, fetchStatus: "fetching", error: null, data: undefined, refetch: vi.fn() };
      if (path.includes("/api/v1/attendance/me/month")) {
        if (state.month403) return { isPending: false, error: new ApiError(403, "forbidden", "Refused"), data: undefined, refetch: vi.fn() };
        const overtime = [{ date: "2026-11-13", status: "REJECTED", minutes: 60, reason: "Left early" }];
        const corrections = [{ date: "2026-11-12", before: { kind: "TIMES", segments: [{ start: 540, end: 1080 }] }, after: { kind: "TIMES", segments: [{ start: 540, end: 1050 }] }, reason: "Late tag", corrected_at: "2026-11-13T00:00:00Z" }];
        return { isPending: false, error: null, data: { month: "2026-11", days: state.days, weeks: [], overtime, corrections }, refetch: vi.fn() };
      }
      if (path.includes("/api/v1/attendance/me/week52")) {
        return {
          isPending: false, error: null, refetch: vi.fn(),
          data: { status: "available", week_start: "2026-11-16", projection: { current_minutes: 2060, projected_minutes: 2400, uncounted_days: state.uncounted, tone: "OK" } },
        };
      }
      if (path.includes("/api/v1/hr/attendance-records/me")) {
        if (state.records403) {
          return {
            isPending: false,
            error: new ApiError(403, "attendance.refuse.missing_grant", "Refused"),
            data: undefined,
            refetch: vi.fn(),
          };
        }
        return {
          isPending: false,
          error: null,
          data: {
            console_clock_out: state.consoleClockOut,
            items: [
              {
                id: "rec-1",
                employee_id: "e1",
                employee_display_name: "Hajun Yun",
                kind: "CLOCK_IN",
                occurred_at: "2026-11-16T00:00:00Z",
                work_date: "2026-11-16",
                state_after: "CLOCKED_IN",
                note: null,
                duplicate: false,
              },
            ],
            next_cursor: null,
          },
          refetch: vi.fn(),
        };
      }
      if (path.includes("/api/v1/users/me")) {
        if (state.meFails) return { isPending: false, error: new ApiError(503, "service_unavailable", ""), data: undefined, refetch: vi.fn() };
        return {
          isPending: false,
          error: null,
          data: {
            id: "u1",
            display_name: "Hajun Yun",
            employee_id: state.employeeLinkStatus === "LINKED" ? "e1" : null,
            employee_name: "Hajun Yun",
            employee_company: "Saeon Group",
            employee_org_unit: "Prod Team 1",
            employee_link_status: state.employeeLinkStatus,
            tenant: { name: "Saeon Group", phase: "OPERATING" },
          },
          refetch: vi.fn(),
        };
      }
      if (path.includes("/api/v1/me/profile")) {
        return { isPending: false, error: null, data: { employee_id: "e1", org_unit: "Prod Team 1" }, refetch: vi.fn() };
      }
      if (path.includes("/api/v2/me/leave")) {
        return {
          isPending: false,
          error: null,
          data: { balance: { remaining_units: state.leaveDays }, requests: { items: [] } },
          refetch: vi.fn(),
        };
      }
      if (path.includes("/api/v1/change-requests")) return { isPending: false, error: null, data: { items: [] }, refetch: vi.fn() };
      if (path.includes("/api/v1/me/inbox-docs")) return { isPending: false, error: null, data: state.payslips, refetch: vi.fn() };
      return { isPending: false, error: null, data: undefined, refetch: vi.fn() };
    },
  };
});

const day = (date: string, over: Partial<OwnDay> = {}): OwnDay => ({
  date, plan: { kind: "WORK", holiday_work: false, shift: { start: 540, end: 1080, breaks: [], minutes: 480 } },
  expected_minutes: 0, approved_minutes: 0, planned_overtime_minutes: 0, waiting_minutes: 0, marks: [], ...over,
});
const times = (start: number, end: number) => ({ kind: "TIMES" as const, segments: [{ start, end }] });
const open = { kind: "NO_SCHEDULE", holiday_work: false } as const;

beforeAll(async () => {
  await loadCatalog("ko");
  // Monday 16 November, noon.
  vi.useFakeTimers({ now: new Date("2026-11-16T03:00:00Z") });
});
afterAll(() => void vi.useRealTimers());
beforeEach(() => {
  state.search = {};
  state.uncounted = 0;
  state.days = [
    day("2026-11-11", { plan: { kind: "WORK", holiday_work: false, shift: { start: 1380, end: 1860, breaks: [], minutes: 420 } }, entry: times(1378, 1865), worked_minutes: 420, night_minutes: 420 }),
    day("2026-11-12", { entry: times(540, 1050), worked_minutes: 450, marks: ["EARLY_OUT"] }),
    day("2026-11-13", { entry: times(540, 1170), worked_minutes: 480, waiting_minutes: 90, marks: ["UNAPPROVED_EXCESS"] }),
    day("2026-11-14", { plan: { kind: "REST_DAY", holiday_work: false } }),
    day("2026-11-16", { clock: { in_minutes: 540 } }),
    day("2026-11-17", { plan: open, marks: ["NO_SCHEDULE"] }), day("2026-11-18", { plan: open, marks: ["NO_SCHEDULE"] }),
  ];
  state.month403 = false;
  state.records403 = false;
  state.consoleClockOut = true;
  state.selfClockReleased = true;
  state.employeeLinkStatus = "LINKED";
  state.meFails = false;
  state.experience = "console";
  state.enabled = {};
  state.pending = [];
  state.leaveDays = "9.500000";
  state.payslips = { items: [], next_cursor: null };
});

const attendanceReads = () => Object.entries(state.enabled).filter(([path]) => path.includes("attendance"));

function render(node: ReactNode) {
  const qc = new QueryClient();
  return renderToStaticMarkup(<QueryClientProvider client={qc}>{node}</QueryClientProvider>);
}

/** The page as its reader hears it: text only, one space between elements. */
const text = (node: ReactNode) => render(node).replace(/<[^>]+>/g, " ").replace(/\s+/g, " ");
/** What the records read below is refused with. */
const denied = new ApiError(403, "attendance.refuse.missing_grant", "Refused");
const night = t.bind(null, "attendanceOverview.interval.NIGHT");
const line = (date: number) => `${date} ${fmtWeekday(`2026-11-${date}`)}`;

test("on a phone my month says what was worked, and each day the plan beside the real times", () => {
  const page = text(<MeAttendancePage />);
  // Three days worked, 22 h 30 min, 7 h of them at night, and what nobody has approved yet.
  expect(page).toContain(`${t("me.attendance.desk.week.worked")} ${fmtMinutes(1350)} `);
  expect(page).toContain(`${t("me.attendance.days.worked")} ${t("me.attendance.schedule.daysValue", { count: 3 })} ${night()} ${fmtMinutes(420)}`);
  expect(page).toContain(`${t("me.attendance.desk.status.WAITING")} ${fmtMinutes(90)}`);
  expect(page).toContain(`${line(16)} 09:00–18:00 09:00– `);
  expect(page).toContain(`${line(11)} 23:00–07:00 22:58–07:05 ${fmtMinutes(420)} ${night()} ${fmtMinutes(420)}`);
  expect(page).toContain(`${line(12)} 09:00–18:00 09:00–17:30 ${fmtMinutes(450)} ${t("attendanceRecords.mark.EARLY_OUT")} ${t("me.attendance.desk.decisions.corrected")}`);
  for (const reason of ["Late tag", "Left early"]) expect(page).toContain(t("me.attendance.desk.decisions.reason", { reason }));
  // Two days nobody has planned are one line, and neither reads as a day off or as wrong.
  expect(page).toContain(`17–18 ${t("me.attendance.plan.open")}`);
  expect(page).not.toContain(t("attendance.dayKind.NO_SCHEDULE"));
  expect(page).not.toMatch(/3[01]:00/);
  // Today, what is to come, then the days gone by from the newest.
  const at = (word: string) => page.indexOf(word);
  expect([at(line(16)), at("17–18"), at(line(14)), at(line(13)), at(line(12))]).toEqual([at(line(16)), at("17–18"), at(line(14)), at(line(13)), at(line(12))].toSorted((x, y) => x - y));
});

test("another month on the phone stays in order, without today's heading", () => {
  vi.setSystemTime(new Date("2026-12-02T03:00:00Z"));
  const page = text(<MeAttendancePage />);
  vi.setSystemTime(new Date("2026-11-16T03:00:00Z"));
  expect(page.indexOf(line(11))).toBeLessThan(page.indexOf("17–18"));
  expect(page).not.toContain(t("me.attendance.days.past"));
});

test.each(["console", "baseline"] as const)("the %s attendance screen offers the clock only where the employee's policy allows it, and asks for no right", (experience) => {
  state.experience = experience;
  expect(render(<MeAttendancePage />)).toContain(`${t("me.attendance.records.clockOut")}</button>`);
  expect(Object.keys(state.enabled).filter(path => path.includes("/access/me"))).toEqual([]);
  state.consoleClockOut = false;
  const page = text(<MeAttendancePage />);
  for (const word of ["me.attendance.records.clockOut", "me.attendance.records.clockIn", "me.attendance.records.title"] as const) expect(page).not.toContain(t(word));
  expect(page).toContain("09:00–18:00");
});

test.each([["phone", MeAttendancePage], ["desk", MeDeskPage]])("on the %s unread clock records take the button away and say so, where people clock in here at all", (_, Page) => {
  state.records403 = true;
  const page = text(<Page />);
  for (const word of ["me.attendance.records.clockIn", "me.attendance.records.clockOut"] as const) expect(page).not.toContain(t(word));
  expect(page).toContain(readFailureText(denied));
  expect(page).toContain(t("common.retry"));
  expect(page).toContain("09:00–18:00");
  state.selfClockReleased = false;
  expect(text(<Page />)).not.toContain(readFailureText(denied));
});

test("the desk's week says when some of its days are not counted yet", () => {
  const note = t("me.attendance.desk.uncounted", { count: 2 });
  expect(render(<MeDeskPage />)).not.toContain(note);
  state.uncounted = 2;
  expect(render(<MeDeskPage />)).toContain(note);
});

test("a month that cannot be read says so and shows no figures; a month without days of mine says that alone", () => {
  state.month403 = true;
  const refused = text(<MeAttendancePage />);
  expect(refused).toContain(t("common.denied.title.plain"));
  expect(refused).not.toContain(t("me.attendance.days.worked"));
  state.month403 = false;
  state.days = [];
  const empty = text(<MeAttendancePage />);
  expect(empty).toContain(t("me.attendance.desk.noDays"));
  expect(empty).not.toContain(t("me.attendance.days.worked"));
});

test("the month keeps its shape while it is read: the figures' names and the lines are there before the days", () => {
  state.pending = ["/attendance/me/month"];
  const html = render(<MeAttendancePage />);
  expect(html).toContain(t("me.attendance.days.worked"));
  expect(html).toContain(t("common.loading"));
  expect(html).toContain(`${t("me.attendance.records.clockOut")}</button>`);
});

test.each([["attendance", () => <MeAttendancePage />], ["desk", () => { state.search = { view: "attendance" }; return <MeDeskPage />; }]] as const)(
  "the %s screen offers no self clock-in until it is released, and still shows the days", (_, page) => {
    state.selfClockReleased = false;
    const html = render(page());
    for (const action of ["clockOut", "clockIn"] as const) expect(html).not.toContain(`>${t(`me.attendance.records.${action}`)}<`);
    expect(html).toContain("09:00–18:00");
  });

test("me desk surfaces honest unlinked notice and secondary query 403 refusals", () => {
  state.employeeLinkStatus = "UNLINKED";
  const unlinkedHtml = render(<MeDeskPage />);
  expect(unlinkedHtml).toContain(t("me.desk.title"));
  expect(unlinkedHtml).toContain(t("me.desk.profile.unlinked"));

  state.employeeLinkStatus = "LINKED";
  state.records403 = true;
  const refusedHtml = render(<MeDeskPage />);
  expect(refusedHtml).toContain(readFailureText(denied));
  expect(refusedHtml).not.toContain(t("me.desk.requests.empty"));
  expect(refusedHtml).not.toContain(t("me.desk.payslips.empty"));
});

test("me attendance tells an account with no employee record why, and sends no attendance read", () => {
  state.employeeLinkStatus = "UNLINKED";
  const html = render(<MeAttendancePage />);
  expect(html).toContain(t("account.status.unlinked"));
  expect(html).toContain(t("me.desk.profile.unlinked"));
  expect(html).not.toContain(t("me.attendance.days.worked"));
  expect(html).toContain(`<span data-link="/account">${t("shell.profile")}</span>`);
  expect(attendanceReads()).toEqual([]);
});

test("me attendance in Classic tells an unlinked account why, under the page's own title and crumb", () => {
  state.employeeLinkStatus = "UNLINKED";
  state.experience = "baseline";
  const html = render(<MeAttendancePage />);
  expect(html).toContain(t("me.attendance.title"));
  expect(html).toContain(`<span data-link="/account">${t("shell.profile")}</span>`);
  expect(html).toContain(t("me.desk.profile.unlinked"));
  expect(attendanceReads().every(([, enabled]) => enabled === false)).toBe(true);
});

test("a failed users/me is the attendance page's failed read, and no attendance read is sent", () => {
  state.meFails = true;
  const html = render(<MeAttendancePage />);
  expect(html).toContain(t("common.loadFailed.title"));
  expect(html).not.toContain(t("account.status.unlinked"));
  expect(attendanceReads().length).toBe(2);
  expect(attendanceReads().every(([, enabled]) => enabled === false)).toBe(true);
});

// A slow read holds back only its own panel: the clock action, the days and the leave request link draw at once,
// and the profile keeps its rows (its own values still on their way) so nothing under it moves when they land.
test("the desk draws every panel whose read has landed while a slow profile and payslip read are still on their way", () => {
  state.pending = ["/api/v1/me/profile", "/api/v1/me/inbox-docs"];
  const html = render(<MeDeskPage />);
  expect(html).toContain(`>${t("me.attendance.records.clockOut")}<`);
  expect(html).toContain("09:00–18:00");
  expect(html).toContain(t("me.desk.leave.title"));
  expect(html).toContain(t("account.selfEdit.phone"));
  expect(html).not.toContain(t("me.desk.payslips.title"));
  // The ledger's fixed-scale days read as stored, less the scale's trailing zeros, and never pass through a float
  // (which would turn the second into ...998) or a rounding formatter (which would cut it to three places).
  expect(html).toContain(`>${t("me.desk.stat.leaveValue", { days: "9.5" })}<`);
  state.leaveDays = "9999999999.999999";
  expect(render(<MeDeskPage />)).toContain(`>${t("me.desk.stat.leaveValue", { days: "9999999999.999999" })}<`);
});

// A payslip page read five at a time with more behind its cursor has no total: the preview says more exist, no count.
test("the desk's payslip preview says more exist when its page has a next cursor, without inventing a total", () => {
  state.payslips = { items: Array.from({ length: 5 }, (_, i) => ({ id: `doc-${i}`, title: `Payslip ${i}`, created_at: "2026-11-25T00:00:00Z", payslip_meta: { attribution_month: "2027-01", period_end: "2026-12-31" } })), next_cursor: "doc-4" };
  const html = render(<MeDeskPage />);
  // December's work paid in January is December's payslip.
  for (const shown of [t("me.desk.previewMore", { shown: 4 }), fmtMonth("2026-12")]) expect(html).toContain(shown);
  expect(html).not.toContain(t("me.desk.previewCount", { shown: 4, total: 5 }));
});
