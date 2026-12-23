// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterAll, beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtMinutes, fmtMonth } from "@console/i18n/format";
import type { OwnDay, OwnMonth } from "../domain/own-month";
import { MeAttendancePage } from "./me-attendance-page";

const day = (date: string, over: Partial<OwnDay> = {}): OwnDay => ({
  date,
  plan: { kind: "WORK", holiday_work: false, shift: { start: 480, end: 1020, breaks: [] } },
  expected_minutes: 0,
  approved_minutes: 0,
  planned_overtime_minutes: 0,
  waiting_minutes: 0,
  marks: [],
  ...over,
});
const times = (start: number, end: number) => ({ kind: "TIMES" as const, segments: [{ start, end }] });

const month: OwnMonth = {
  month: "2026-11",
  days: [
    day("2026-11-06", { entry: times(478, 1110), worked_minutes: 480, waiting_minutes: 90, marks: ["UNAPPROVED_EXCESS"] }),
    day("2026-11-09", { entry: times(475, 1148), worked_minutes: 600, approved_minutes: 120 }),
    day("2026-11-10", { expected_minutes: 480 }),
    day("2026-11-14", { plan: { kind: "REST_DAY", holiday_work: false }, planned_overtime_minutes: 240, expected_minutes: 240 }),
  ],
  weeks: [{ week_start: "2026-11-09", worked_minutes: 600, projected_minutes: 2880, standard_minutes: 2400, limit_minutes: 3120, tone: "WARN" }],
  overtime: [
    { date: "2026-11-06", status: "WAITING", from_minutes: 1020, to_minutes: 1110, minutes: 90 },
    { date: "2026-11-02", status: "REJECTED", from_minutes: 1020, to_minutes: 1080, minutes: 60, reason: "Stayed for a private errand" },
  ],
  corrections: [{ date: "2026-11-03", before: times(478, 1180), after: times(478, 1140), reason: "Late tag", corrected_at: "2026-11-05T00:00:00Z" }],
};
const clockIn = { id: "c1", kind: "CLOCK_IN", work_date: "2026-11-10", occurred_at: "2026-11-09T22:52:00Z", state_after: "CLOCKED_IN" };

const state = vi.hoisted(() => ({ month: undefined as unknown, clocks: [] as unknown[], level: "edit", released: true, reads: [] as string[] }));

vi.mock("../../../lib/react/use-desktop", () => ({ useIsDesktop: () => true }));
vi.mock("../../../lib/release-toggles", () => ({ useReleaseToggle: () => state.released }));
vi.mock("@tanstack/react-router", () => ({
  getRouteApi: () => ({ useSearch: () => ({}), useNavigate: () => vi.fn() }),
  Link: ({ children, to }: { children: ReactNode; to: string }) => <span data-link={to}>{children}</span>,
}));
vi.mock("@tanstack/react-query", async original => ({
  ...(await original<typeof import("@tanstack/react-query")>()),
  useQueryClient: () => ({}),
  useMutation: () => ({ error: null, isPending: false, mutate: vi.fn() }),
  useQuery: (opts: object) => {
    const path = String(Object.values(opts).find(Array.isArray)?.[0]);
    state.reads.push(path);
    const data = path.endsWith("/attendance/me/month") ? state.month
      : path.endsWith("/attendance-records/me") ? { items: state.clocks, console_clock_out: true }
      : path.endsWith("/attendance/me/exceptions") ? { items: [] }
      : path.endsWith("/access/me") ? { is_ops: false, entries: [{ domain: "attendance", enforcement: "ENFORCED", level: state.level }] }
      : path.endsWith("/users/me") ? { employee_id: "e1", employee_link_status: "LINKED" }
      : undefined;
    return { isPending: false, error: null, data, refetch: vi.fn() };
  },
}));

beforeAll(async () => {
  await loadCatalog("ko");
  vi.useFakeTimers({ now: new Date("2026-11-10T00:12:00Z") });
});
afterAll(() => void vi.useRealTimers());
beforeEach(() => Object.assign(state, { month, clocks: [clockIn], level: "edit", released: true, reads: [] }));

/** The page as its reader hears it: text only, one space between elements. */
const text = () => renderToStaticMarkup(<MeAttendancePage />).replace(/<[^>]+>/g, " ").replace(/\s+/g, " ");

test("a desktop shows the server's own month and never asks for the week read the phone screen uses", () => {
  const page = text();
  const eleven = fmtMonth("2026-11", "name");
  expect(page).toContain(`${t("me.attendance.recordState.CLOCKED_IN")} ${t("me.attendance.recordKind.CLOCK_IN")} 07:52 KST`);
  expect(page).toContain(`${t("me.attendance.desk.weekWorked", { week: t("attendance.period.thisWeek") })} ${fmtMinutes(600)}`);
  expect(page).toContain(`${t("me.attendance.week52.projected")} ${fmtMinutes(2880)} ${t("me.attendance.desk.toLimit", { limit: fmtMinutes(3120), left: fmtMinutes(240) })}`);
  expect(page).toContain(`${t("me.attendance.desk.scheduled", { month: eleven })} ${t("me.attendance.schedule.daysValue", { count: 3 })}`);
  expect(page).toContain(`${t("me.attendance.desk.approved", { month: eleven })} ${fmtMinutes(120)} ${t("me.attendance.desk.plannedOnRestDays", { time: fmtMinutes(240) })}`);
  expect(page).toContain(`${t("me.attendance.desk.waiting")} ${fmtMinutes(90)} ${t("me.attendance.desk.refusedCount", { count: 1 })}`);
  expect(state.reads.filter(path => /week52|schedule/.test(path))).toEqual([]);
});

test("each decision shows its overtime, and a refusal and a correction show their reasons", () => {
  const page = text();
  expect(page).toContain(`17:00–18:30 ${fmtMinutes(90)} ${t("me.attendance.desk.status.WAITING")}`);
  expect(page).toContain(`17:00–18:00 ${fmtMinutes(60)} ${t("me.attendance.desk.status.REJECTED")} ${t("me.attendance.desk.decisions.reason", { reason: "Stayed for a private errand" })}`);
  expect(page).toContain(`07:58–19:40 → 07:58–19:00 ${t("me.attendance.desk.decisions.corrected")} ${t("me.attendance.desk.decisions.reason", { reason: "Late tag" })}`);
});

test("the clock button is offered only where clocking is released and granted", () => {
  const offered = () => renderToStaticMarkup(<MeAttendancePage />).includes(`>${t("me.attendance.records.clockOut")}<`);
  expect(offered()).toBe(true);
  state.released = false;
  expect(offered()).toBe(false);
  state.released = true;
  state.level = "view";
  expect(offered()).toBe(false);
});

test("a day without a clock record says so beside the shift that is owed", () => {
  state.clocks = [];
  expect(text()).toContain(`${t("me.attendance.desk.noClock")} 08:00–17:00`);
});

test("a person with no workplace is told why the month is empty and keeps their clock records", () => {
  state.month = { month: "2026-11", days: [], weeks: [], overtime: [], corrections: [] };
  const page = text();
  expect(page).toContain(t("me.attendance.schedule.refusedTitle"));
  expect(page).toContain(t("me.attendance.desk.decisions.empty"));
  expect(page).toContain("07:52 KST");
  expect(page).not.toContain(t("me.attendance.desk.week.total"));
});
