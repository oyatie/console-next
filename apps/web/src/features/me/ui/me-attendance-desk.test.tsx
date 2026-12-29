// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterAll, beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtDateShortWeekday, fmtMinutes, fmtMonth } from "@console/i18n/format";
import { ApiError } from "../../../reference/authz/api";
import type { OwnDay, OwnMonth } from "../domain/own-month";
import { spanText } from "../present";
import { MeAttendancePage } from "./me-attendance-page";

const day = (date: string, over: Partial<OwnDay> = {}): OwnDay => ({
  date,
  plan: { kind: "WORK", holiday_work: false, shift: { start: 480, end: 1020, breaks: [], minutes: 540 } },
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
  weeks: [{ week_start: "2026-11-09", worked_minutes: 600, projected_minutes: 2880, standard_minutes: 2400, limit_minutes: 3120, uncounted_days: 0, tone: "WARN" }],
  overtime: [
    { date: "2026-11-06", status: "WAITING", from_minutes: 1020, to_minutes: 1110, minutes: 90 },
    { date: "2026-11-02", status: "REJECTED", from_minutes: 1020, to_minutes: 1080, minutes: 60, reason: "Stayed for a private errand" },
  ],
  corrections: [{ date: "2026-11-03", before: times(478, 1180), after: times(478, 1140), reason: "Late tag", corrected_at: "2026-11-05T00:00:00Z" }],
};
const clockIn = { id: "c1", kind: "CLOCK_IN", work_date: "2026-11-10", occurred_at: "2026-11-09T22:52:00Z", state_after: "CLOCKED_IN" };

const state = vi.hoisted(() => ({ month: undefined as unknown, clocks: [] as unknown[], shift: undefined as unknown, level: "edit", released: true, reads: [] as string[], failed: undefined as unknown, exceptions: [] as unknown[] }));

vi.mock("../../../lib/react/use-desktop", () => ({ useIsDesktop: () => true }));
vi.mock("../../../lib/release-toggles", () => ({ useReleaseToggle: () => state.released, useReleaseTogglesReady: () => true }));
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
    if (state.failed && path.endsWith("/attendance/me/month")) return { isPending: false, error: state.failed, data: undefined, refetch: vi.fn() };
    const data = path.endsWith("/attendance/me/month") ? state.month
      : path.endsWith("/attendance-records/me") ? { items: state.clocks, console_clock_out: true, open_shift: state.shift }
      : path.endsWith("/attendance/me/exceptions") ? { items: state.exceptions }
      : path.endsWith("/access/me") ? { is_ops: false, entries: [{ domain: "attendance", enforcement: "ENFORCED", level: state.level, scope: { kind: "TENANT" } }] }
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
beforeEach(() => Object.assign(state, { month, clocks: [clockIn], shift: undefined, level: "edit", released: true, reads: [], failed: undefined, exceptions: [] }));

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

test("the week's plan says when the breaks of a day are", () => {
  const shift = { start: 480, end: 1020, breaks: [{ start: 720, end: 780 }, { start: 900, end: 910 }], minutes: 470 };
  state.month = { ...month, days: [day("2026-11-10", { plan: { kind: "WORK", holiday_work: false, shift } })] };
  const rest = t("attendanceOverview.interval.BREAK");
  expect(text()).toContain(`08:00–17:00 ${rest} 12:00–13:00 ${rest} 15:00–15:10`);
});

const waitingOn = (date: string, minutes: number) => ({ date, status: "WAITING" as const, from_minutes: 480 - minutes, to_minutes: 480, minutes });

test("many days waiting show the newest three and one row with the number and the time of the rest", () => {
  // As the server sends them: the oldest first, then what was decided.
  const waiting = ["02", "03", "04", "05", "06"].map((d, i) => waitingOn(`2026-11-${d}`, 5 + i));
  state.month = { ...month, corrections: [], overtime: [...waiting, ...month.overtime.slice(1)] };
  const page = text();
  const row = (at: number) => `${fmtDateShortWeekday(waiting[at]!.date)} · ${spanText(waiting[at]!.from_minutes, 480)} ${fmtMinutes(waiting[at]!.minutes)}`;
  const more = `${t("me.attendance.desk.decisions.more", { count: 2 })} ${fmtMinutes(11)} ${t("register.run.showAll")}`;
  const order = [row(4), row(3), row(2), more, `17:00–18:00 ${fmtMinutes(60)}`].map(part => page.indexOf(part));
  expect(order).not.toContain(-1);
  expect(order).toEqual(order.toSorted((a, b) => a - b));
  for (const at of [0, 1]) expect(page).not.toContain(row(at));
  expect(page).toContain(t("me.attendance.desk.waitingCount", { count: 5 }));
});

test("up to three days waiting stand alone", () => {
  expect(text()).not.toContain(t("register.run.showAll"));
});

test("a clock record says a state only while it is open or was never closed", () => {
  const at = (id: string, kind: string, date: string, time: string) => ({ id, kind, work_date: date, occurred_at: `${date}T${time}:00+09:00`, state_after: kind === "CLOCK_IN" ? "CLOCKED_IN" : "OFF_DUTY" });
  state.clocks = [clockIn, at("c2", "CLOCK_OUT", "2026-11-09", "19:00"), at("c3", "CLOCK_IN", "2026-11-09", "08:00"), at("c4", "CLOCK_IN", "2026-11-05", "07:58")];
  const list = text().split(t("me.attendance.records.title")).at(-1)!;
  const [clockedIn, clockedOut, working, missing] = [t("me.attendance.recordKind.CLOCK_IN"), t("me.attendance.recordKind.CLOCK_OUT"), t("me.attendance.recordState.CLOCKED_IN"), t("attendanceRecords.mark.MISSING_OUT")];
  expect(list).toContain(`${clockedIn} ${working} 07:52 KST`);
  expect(list).toContain(`${clockedOut} 19:00 KST`);
  expect(list).toContain(`${clockedIn} 08:00 KST`);
  expect(list).toContain(`${clockedIn} ${missing} 07:58 KST`);
  expect(list.split(working)).toHaveLength(2);
  expect(list).not.toContain(t("me.attendance.records.col.state"));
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

test("a night shift stays the one it began as after midnight", () => {
  const night: OwnDay["plan"] = { kind: "WORK", holiday_work: false, shift: { start: 1320, end: 1800, breaks: [], minutes: 480 } };
  state.month = { ...month, days: [day("2026-11-09", { plan: night, clock: { in_minutes: 1315 } }), day("2026-11-10", { plan: night, expected_minutes: 480 })] };
  state.clocks = [{ ...clockIn, work_date: "2026-11-09", occurred_at: "2026-11-09T12:55:00Z" }];
  state.shift = { work_date: "2026-11-09", missing_out: false, next: "CLOCK_OUT" };
  const page = text();
  const working = t("me.attendance.recordState.CLOCKED_IN");
  expect(page).toContain(`${t("me.attendance.desk.shiftOf", { date: fmtDateShortWeekday("2026-11-09") })} ${working} 22:00–06:00 (+1) · ${t("me.attendance.recordKind.CLOCK_IN")} 21:55 KST`);
  expect(page).not.toContain(t("me.attendance.desk.noClock"));
  expect(page.split(working)).toHaveLength(4); // the strip, the day's row and the clock list
});

test("a forgotten clock-out is missing once its shift should have ended, and today starts afresh", () => {
  const missing = t("attendanceRecords.mark.MISSING_OUT");
  const note = t("me.attendance.clock.missed", { date: fmtDateShortWeekday("2026-11-10") });
  state.month = { ...month, days: [day("2026-11-10", { clock: { in_minutes: 472 }, missing_out: true })] };
  state.shift = { work_date: "2026-11-10", missing_out: true, next: "CLOCK_OUT" };
  const page = text();
  expect(page).toContain(`${t("me.attendance.desk.today", { date: fmtDateShortWeekday("2026-11-10") })} ${missing}`);
  expect(page).not.toContain(t("me.attendance.recordState.CLOCKED_IN"));
  // It can still be clocked out here, so nobody else is asked.
  expect(page).toContain(t("me.attendance.records.clockOut"));
  expect(page).not.toContain(note);

  state.month = { ...month, days: [day("2026-11-09", { clock: { in_minutes: 472 }, missing_out: true }), day("2026-11-10")] };
  state.clocks = [{ ...clockIn, work_date: "2026-11-09" }];
  state.shift = { work_date: "2026-11-09", missing_out: true, next: "CLOCK_IN" };
  const next = text();
  expect(next).toContain(t("me.attendance.clock.missedLate", { date: fmtDateShortWeekday("2026-11-09") }));
  expect(next).toContain(`${t("me.attendance.desk.today", { date: fmtDateShortWeekday("2026-11-10") })} ${t("me.attendance.desk.noClock")} 08:00–17:00`);
  expect(next).toContain(t("me.attendance.records.clockIn"));
});

test("clock times without a record show on their day, and no figure of the week passes for complete", () => {
  state.month = {
    ...month,
    days: [
      day("2026-11-09", { clock: { in_minutes: 475, out_minutes: 1148, clocked_minutes: 673 }, marks: ["NO_RECORD"] }),
      day("2026-11-10", { clock: { in_minutes: 472 }, expected_minutes: 480 }),
    ],
    weeks: [{ ...month.weeks[0], worked_minutes: 0, projected_minutes: 1920, uncounted_days: 2, tone: "UNKNOWN" }],
  };
  const page = text();
  const note = t("me.attendance.desk.uncounted", { count: 2 });
  expect(page).toContain(`${t("me.attendance.desk.weekWorked", { week: t("attendance.period.thisWeek") })} ${fmtMinutes(0)} ${note}`);
  expect(page).toContain(`${t("me.attendance.week52.projected")} ${fmtMinutes(1920)} ${note}`);
  expect(page).not.toContain(t("me.attendance.desk.limit.left", { time: fmtMinutes(1200) }));
  expect(page).toContain(`${t("me.attendance.desk.week.totalValue", { worked: fmtMinutes(0), projected: fmtMinutes(1920) })} · ${note}`);
  expect(page).toContain(`08:00–17:00 07:55 19:08 — ${t("me.attendance.desk.state.UNCOUNTED")}`);
  expect(page).toContain(`07:52 — ${t("me.attendance.desk.planned", { time: fmtMinutes(480) })} ${t("me.attendance.recordState.CLOCKED_IN")}`);
});

test("the week's total names the hours scheduled in it, and the bar the line overtime starts at", () => {
  const page = text();
  // Two workdays of nine hours in the shown days, whatever the weekly line is.
  expect(page).toContain(`${t("me.attendance.desk.week.total")} ${t("me.attendance.desk.week.scheduled", { time: fmtMinutes(1080) })}`);
  expect(page).toContain(t("me.attendance.desk.limit.standard", { time: fmtMinutes(2400) }));
});

test.each([[503, "common.loadFailed.title"], [403, "common.denied.title.plain"]] as const)("a month read answered with %d shows that, never an empty month", (status, title) => {
  state.failed = new ApiError(status, status === 403 ? "forbidden" : "service_unavailable", "Refused");
  const page = text();
  expect(page).toContain(t(title));
  for (const absent of ["me.attendance.schedule.refusedTitle", "me.attendance.desk.noDays", "me.attendance.desk.waiting"] as const) expect(page).not.toContain(t(absent));
});

test("only a decision's own words are called a reason; a finding still open shows what was found", () => {
  const finding = { kind: "NO_SHOW", work_date: "2026-11-04", detail: "Clock-out missing" };
  state.exceptions = [{ ...finding, id: "x1", status: "OPEN" }, { ...finding, id: "x2", status: "RESOLVED", resolution: { reason: "Checked with the gate" } }];
  const page = text();
  const reason = (value: string) => t("me.attendance.desk.decisions.reason", { reason: value });
  expect(page).toContain("Clock-out missing");
  expect(page).not.toContain(reason("Clock-out missing"));
  expect(page).toContain(reason("Checked with the gate"));
});

test("a month with no days of mine says so and keeps my clock records", () => {
  state.month = { month: "2026-11", days: [], weeks: [], overtime: [], corrections: [] };
  const page = text();
  expect(page).toContain(t("me.attendance.desk.noDays"));
  expect(page).not.toContain(t("me.attendance.schedule.refusedTitle"));
  expect(page).toContain(`${t("me.attendance.desk.scheduled", { month: fmtMonth("2026-11", "name") })} ${t("me.attendance.schedule.daysValue", { count: 0 })}`);
  expect(page).toContain(t("me.attendance.desk.decisions.empty"));
  expect(page).toContain("07:52 KST");
  expect(page).not.toContain(t("me.attendance.desk.week.total"));
});
