// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtMinutes, fmtMonth } from "@console/i18n/format";
import { ApiError } from "../../../reference/authz/api";
import { MeAttendancePage } from "./me-attendance-page";
import { MeDeskPage } from "./me-desk-page";

const state = vi.hoisted(() => ({
  search: {} as { month?: string; view?: "overview" | "attendance" | "requests" | "documents" },
  week52Status: "ok" as "ok" | "not_available",
  uncounted: 0,
  schedule403: false,
  records403: false,
  canClock: true,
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
      if (path.includes("/api/v1/attendance/me/schedule")) {
        if (state.schedule403) {
          return {
            isPending: false,
            error: new ApiError(403, "employee_not_placed", "Unplaced"),
            data: undefined,
            refetch: vi.fn(),
          };
        }
        return {
          isPending: false, error: null, refetch: vi.fn(),
          data: { month: "2026-11", work_days: 20, days: [{ date: "2026-11-16", kind: "WORK", shift: { start: 540, end: 1080, breaks: [{ start: 720, end: 770 }, { start: 900, end: 910 }] }, holiday_name: null }] },
        };
      }
      if (path.includes("/api/v1/attendance/me/week52")) {
        return {
          isPending: false, error: null, refetch: vi.fn(),
          data: state.week52Status === "not_available"
            ? { status: "not_available", week_start: "2026-11-16", reason: "no_schedule" }
            : { status: "available", week_start: "2026-11-16", projection: { current_minutes: 2060, projected_minutes: 2400, uncounted_days: state.uncounted, tone: "OK" } },
        };
      }
      if (path.includes("/api/v1/attendance/me/exceptions")) {
        return {
          isPending: false,
          error: null,
          data: { items: [], next_cursor: null },
          refetch: vi.fn(),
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
      if (path.includes("/api/v1/access/me")) {
        return {
          isPending: false,
          error: null,
          data: {
            is_ops: false,
            phase: "OPERATING",
            entries: state.canClock
              ? [
                  {
                    grant_id: "g-att",
                    role_id: "r1",
                    role_name_ko: "Self",
                    domain: "attendance",
                    level: "edit",
                    enforcement: "ENFORCED",
                    valid_from: "2026-01-01T00:00:00Z",
                    scope: { kind: "DEPARTMENT", node_id: "d1", include_descendants: false },
                    caveats: [],
                  },
                ]
              : [],
            decisions: {},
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

beforeAll(() => loadCatalog("ko"));
beforeEach(() => {
  state.search = {};
  state.week52Status = "ok";
  state.uncounted = 0;
  state.schedule403 = false;
  state.records403 = false;
  state.canClock = true;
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

test("me attendance renders week52 hours, schedule, and gated clock action in console mode", () => {
  const html = render(<MeAttendancePage />);
  expect(html).toContain(t("me.attendance.title"));
  expect(html).toContain(t("me.attendance.records.clockOut"));
  expect(html).toContain(["09:00–18:00", ...["12:00–12:50", "15:00–15:10"].map(time => `${t("attendanceOverview.interval.BREAK")} ${time}`)].map(part => `<span>${part}</span>`).join(""));
});

test.each(["console", "baseline"] as const)("the %s attendance screen follows the employee clock-out policy", (experience) => {
  state.experience = experience;
  state.consoleClockOut = false;
  const barred = new RegExp(`<button[^>]*aria-disabled="true"[^>]*>(<svg.*?</svg>)?${t("me.attendance.records.clockOut")}<.*${t("me.attendance.clock.barred")}`, "s");
  expect(render(<MeAttendancePage />)).toMatch(barred);
  state.consoleClockOut = true;
  expect(render(<MeAttendancePage />)).toContain(`${t("me.attendance.records.clockOut")}</button>`);
  expect(render(<MeAttendancePage />)).not.toMatch(barred);
});

test("the desk withholds the clock action when the previous attendance record is unreadable", () => {
  state.search = { view: "attendance" };
  state.records403 = true;
  const html = render(<MeDeskPage />);
  expect(html).not.toContain(`>${t("me.attendance.records.clockIn")}<`);
});

test("me attendance renders honest not-provided label when week52 is not available", () => {
  state.week52Status = "not_available";
  const html = render(<MeAttendancePage />);
  expect(html).toContain(t("me.attendance.week52.notAvailable"));
});

test("the phone's week and the desk's say when some of its days are not counted yet", () => {
  const note = t("me.attendance.desk.uncounted", { count: 2 });
  const times = (html: string) => html.split(note).length - 1;
  expect([times(render(<MeAttendancePage />)), times(render(<MeDeskPage />))]).toEqual([0, 0]);
  state.uncounted = 2;
  expect([times(render(<MeAttendancePage />)), times(render(<MeDeskPage />))]).toEqual([2, 1]);
});

test("me attendance isolates schedule 403 inline without hiding clock records or week52", () => {
  state.schedule403 = true;
  const html = render(<MeAttendancePage />);
  expect(html).toContain(t("me.attendance.schedule.refusedTitle"));
  expect(html).toContain(t("me.attendance.records.title"));
  expect(html).toContain(fmtMinutes(2060));
});

test("me attendance hides clock button when attendance write grant is missing", () => {
  state.canClock = false;
  const html = render(<MeAttendancePage />);
  expect(html).not.toContain(`>${t("me.attendance.records.clockOut")}<`);
  expect(html).not.toContain(`>${t("me.attendance.records.clockIn")}<`);
});

test.each([["attendance", () => <MeAttendancePage />], ["desk", () => { state.search = { view: "attendance" }; return <MeDeskPage />; }]] as const)(
  "the %s screen offers no self clock-in until it is released, and still shows the records", (_, page) => {
    state.selfClockReleased = false;
    const html = render(page());
    for (const action of ["clockOut", "clockIn"] as const) expect(html).not.toContain(`>${t(`me.attendance.records.${action}`)}<`);
    expect(html).toContain(t("me.attendance.records.title"));
  });

test("me desk surfaces honest unlinked notice and secondary query 403 refusals", () => {
  state.employeeLinkStatus = "UNLINKED";
  const unlinkedHtml = render(<MeDeskPage />);
  expect(unlinkedHtml).toContain(t("me.desk.title"));
  expect(unlinkedHtml).toContain(t("me.desk.profile.unlinked"));

  state.employeeLinkStatus = "LINKED";
  state.records403 = true;
  const refusedHtml = render(<MeDeskPage />);
  expect(refusedHtml).toContain("attendance.refuse.missing_grant");
  expect(refusedHtml).not.toContain(t("me.desk.requests.empty"));
  expect(refusedHtml).not.toContain(t("me.desk.payslips.empty"));
});

test("me attendance tells an account with no employee record why, and sends no attendance read", () => {
  state.employeeLinkStatus = "UNLINKED";
  const html = render(<MeAttendancePage />);
  expect(html).toContain(t("account.status.unlinked"));
  expect(html).toContain(t("me.desk.profile.unlinked"));
  expect(html).not.toContain(t("me.attendance.records.title"));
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
  expect(attendanceReads().length).toBe(4);
  expect(attendanceReads().every(([, enabled]) => enabled === false)).toBe(true);
});

// A slow read holds back only its own panel: the clock action, the records and the leave request link draw at once,
// and the profile keeps its rows (its own values still on their way) so nothing under it moves when they land.
test("the desk draws every panel whose read has landed while a slow profile and payslip read are still on their way", () => {
  state.pending = ["/api/v1/me/profile", "/api/v1/me/inbox-docs"];
  const html = render(<MeDeskPage />);
  expect(html).toContain(`>${t("me.attendance.records.clockOut")}<`);
  expect(html).toContain(t("me.attendance.records.title"));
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
