// SPDX-License-Identifier: LicenseRef-Proprietary
// The approved board's month for the hero: Tuesday 10 November 2026 at 09:12, a week heading for 48 of 52 hours.
import type { Page } from "@playwright/test";
import type { components } from "@console/api";
import { t, type MessageId } from "@console/i18n";
import { id } from "./fixtures";
import { mockRoute } from "./route";
import { saeonHeroUser, saeonUniverse } from "./saeon";

type S = components["schemas"];
type Day = S["OwnAttendanceMonth"]["days"][number];

export const OWN_MONTH_NOW = new Date("2026-11-10T09:12:00+09:00");
const TODAY = "2026-11-10";
const DAY_MS = 86_400_000;
const iso = (ms: number) => new Date(ms).toISOString().slice(0, 10);
const LUNCH = { start: 720, end: 780 };
const FULL = { shift: { start: 480, end: 1020, breaks: [LUNCH], minutes: 480 }, standard: 2400 };
const words = saeonUniverse.ownMonth;

type Schedule = typeof FULL;
type OwnMonthCase = { schedule?: Schedule; days?: Record<string, Partial<Day>> };

const times = (start: number, end: number): S["OwnAttendanceEntry"] => ({ kind: "TIMES", segments: [{ start, end }] });
const minutesOf = (from: number, to: number) => Math.max(0, to - from);

/** A recorded day as the server counts it: breaks out, every minute outside the shift worked, and waiting unless somebody decided it. */
function recorded(start: number, end: number, { shift } = FULL, decided: { approved?: number; refused?: number } = {}): Partial<Day> {
  const { approved = 0, refused = 0 } = decided;
  const open = minutesOf(start, shift.start) + minutesOf(shift.end, end) - approved;
  return {
    entry: times(start, end),
    worked_minutes: end - start - shift.breaks.reduce((sum, b) => sum + minutesOf(Math.max(b.start, start), Math.min(b.end, end)), 0),
    approved_minutes: approved,
    waiting_minutes: open - refused,
    marks: open > 0 ? ["UNAPPROVED_EXCESS"] : [],
  };
}

const TODAY_CLOCKED_IN: Partial<Day> = { entry: { kind: "CLOCK_IN_ONLY", segments: [{ start: 472, end: 472 }] }, marks: ["MISSING_OUT"] };
const DAYS: Record<string, Partial<Day>> = {
  "2026-11-02": recorded(480, 1080, FULL, { refused: 60 }),
  "2026-11-06": recorded(478, 1110),
  "2026-11-09": recorded(480, 1140, FULL, { approved: 120 }),
  "2026-11-10": TODAY_CLOCKED_IN,
  "2026-11-12": { planned_overtime_minutes: 120, expected_minutes: 600 },
  "2026-11-14": { planned_overtime_minutes: 240, expected_minutes: 240 },
  "2026-11-17": { plan: { kind: "CONTRACTUAL_HOLIDAY", holiday_work: false, holiday_name: words.holidayName } },
};

/** Thirty hours a week: twelve more by law, so 42, and overtime that takes this week to 40. */
const SHORT = { shift: { start: 540, end: 930, breaks: [{ start: 720, end: 750 }], minutes: 360 }, standard: 1800 };
export const PART_TIME: OwnMonthCase = {
  schedule: SHORT,
  days: {
    "2026-11-09": recorded(540, 1110, SHORT, { approved: 180 }),
    "2026-11-10": TODAY_CLOCKED_IN,
    "2026-11-12": { planned_overtime_minutes: 180, expected_minutes: 540 },
    "2026-11-14": { planned_overtime_minutes: 240, expected_minutes: 240 },
  },
};
/** A morning off last week and an afternoon off this week. */
export const HALF_DAYS: OwnMonthCase = {
  days: {
    ...DAYS,
    "2026-11-04": { entry: times(780, 1020), worked_minutes: 240, half_leave: ["AM"] },
    "2026-11-11": { half_leave: ["PM"], expected_minutes: 240 },
  },
};
const NIGHT = { shift: { start: 1380, end: 1860, breaks: [{ start: 1620, end: 1680 }], minutes: 420 }, standard: 2400 };
const OPEN: Partial<Day> = { plan: { kind: "NO_SCHEDULE", holiday_work: false }, expected_minutes: 0, marks: ["NO_SCHEDULE"] };
/** What a phone's list has to say of a month: leave, a night shift, a clock-out forgotten, a Saturday worked and not decided, and nothing planned from the 16th on. */
export const MANY_KINDS: OwnMonthCase = {
  days: {
    ...DAYS,
    "2026-11-04": { entry: undefined, worked_minutes: undefined, off_work: "ANNUAL_LEAVE", marks: [] },
    "2026-11-05": { ...recorded(1378, 1865, NIGHT), plan: { kind: "WORK", holiday_work: false, shift: NIGHT.shift }, waiting_minutes: 0, worked_minutes: 420, night_minutes: 420, marks: [] },
    "2026-11-06": { entry: undefined, worked_minutes: undefined, clock: { in_minutes: 495 }, missing_out: true, marks: ["MISSING_OUT"] },
    "2026-11-07": { entry: times(540, 780), worked_minutes: 240, waiting_minutes: 240, marks: ["WORK_ON_REST_DAY"] },
    ...Object.fromEntries(Array.from({ length: 21 }, (_, n) => [iso(Date.UTC(2026, 10, 16 + n)), OPEN])),
  },
};
/** Yesterday and today hold clock events that no record has taken up yet. */
export const CLOCKS_ONLY: OwnMonthCase = {
  days: {
    ...DAYS,
    "2026-11-09": { entry: undefined, worked_minutes: undefined, marks: ["NO_RECORD"], clock: { in_minutes: 480, out_minutes: 1140 } },
    "2026-11-10": { clock: { in_minutes: 472 } },
  },
};

function day(date: string, schedule: Schedule, days: Record<string, Partial<Day>>): Day {
  const weekday = new Date(`${date}T00:00:00Z`).getUTCDay();
  const works = weekday % 6 !== 0;
  const own = days[date];
  const plan: Day["plan"] = own?.plan ?? { kind: works ? "WORK" : weekday ? "REST_DAY" : "WEEKLY_HOLIDAY", holiday_work: false, ...(works ? { shift: schedule.shift } : {}) };
  const past = date < TODAY;
  return {
    date,
    plan,
    expected_minutes: !past && plan.kind === "WORK" ? schedule.shift.minutes : 0,
    approved_minutes: 0,
    planned_overtime_minutes: 0,
    waiting_minutes: 0,
    marks: [],
    ...(past && plan.kind === "WORK" ? recorded(schedule.shift.start, schedule.shift.end, schedule) : {}),
    ...own,
  };
}

/** A decision made the day before the work. */
const decided = (date: string, status: "APPROVED" | "REJECTED", from: number, to: number, reason: string) =>
  ({ date, status, from_minutes: from, to_minutes: to, minutes: to - from, reason, decided_at: `${iso(Date.parse(date) - DAY_MS)}T10:00:00+09:00` });

/** Overtime approved for a day: after its shift, or from eight on a day off. */
function approvedRow({ date, plan, approved_minutes, planned_overtime_minutes }: Day) {
  const minutes = approved_minutes + planned_overtime_minutes;
  const from = plan.shift?.end ?? 480;
  return minutes ? [decided(date, "APPROVED", from, from + minutes, words.approvedReason)] : [];
}

/** A day's one waiting row, with its clock times when only one stretch is open. */
function waitingRow({ date, entry, plan, waiting_minutes: minutes }: Day): S["OwnAttendanceMonth"]["overtime"] {
  const [worked] = entry?.segments ?? [];
  if (!minutes || !worked || !plan.shift) return [];
  const open = [[worked.start, plan.shift.start], [plan.shift.end, worked.end]].filter(([from, to]) => from! < to!);
  const [from, to] = open.length === 1 ? open[0]! : [];
  return [{ date, status: "WAITING", minutes, ...(from === undefined ? {} : { from_minutes: from, to_minutes: to }) }];
}

/** `month` in whole weeks, counted from the days as the server counts them; the decisions and corrections are November's. */
export function saeonOwnMonth(month = "2026-11", { schedule = FULL, days: own = DAYS }: OwnMonthCase = {}): S["OwnAttendanceMonth"] {
  const first = Date.parse(`${month}-01T00:00:00Z`);
  const last = Date.UTC(Number(month.slice(0, 4)), Number(month.slice(5, 7)), 0);
  const days: Day[] = [];
  for (let at = first - ((new Date(first).getUTCDay() + 6) % 7) * DAY_MS; at <= last || new Date(at).getUTCDay() !== 1; at += DAY_MS) days.push(day(iso(at), schedule, own));
  // A shorter contract lowers the 48-hour warning and the 52-hour limit by the hours it is short.
  const short = 2400 - schedule.standard;
  const weeks = Array.from({ length: days.length / 7 }, (_, n) => {
    const week = days.slice(n * 7, n * 7 + 7);
    const worked = week.reduce((sum, d) => sum + (d.worked_minutes ?? 0), 0);
    const projected = worked + week.reduce((sum, d) => sum + d.expected_minutes, 0);
    const uncounted = week.filter(d => d.clock);
    const tone = projected >= 3120 - short ? "DANGER" : projected >= 2880 - short ? "WARN" : uncounted.some(d => d.date < TODAY) ? "UNKNOWN" : "OK";
    return { week_start: week[0]!.date, worked_minutes: worked, projected_minutes: projected, standard_minutes: schedule.standard, limit_minutes: 3120 - short, uncounted_days: uncounted.length, tone } as const;
  });
  const mine = days.filter(d => d.date.startsWith(month));
  const board = month === "2026-11" && own["2026-11-02"] === DAYS["2026-11-02"];
  return {
    month,
    days,
    weeks,
    overtime: [
      ...mine.flatMap(waitingRow),
      ...mine.toReversed().flatMap(approvedRow),
      ...(board ? [decided("2026-11-02", "REJECTED", 1020, 1080, words.refusedReason)] : []),
    ],
    corrections: board ? [{ date: "2026-11-03", before: times(480, 1060), after: times(480, 1020), reason: words.correctedReason, corrected_at: "2026-11-05T09:00:00+09:00" }] : [],
  };
}

/** The hero's clock records behind that month, newest first. */
export function saeonOwnClockRecords(): S["EmployeeAttendanceRecord"][] {
  const hero = saeonHeroUser();
  const clocks: readonly [string, string][] = [["10", "07:52"], ["09", "19:00"], ["09", "08:00"], ["06", "18:30"], ["06", "07:58"], ["05", "17:00"], ["05", "08:00"], ["04", "17:00"]];
  return clocks.map(([date, time], i) => {
    const out = time > "12:00";
    return {
      id: id(8900 + i),
      employee_id: hero.employee_id!,
      employee_display_name: hero.employee_name!,
      kind: out ? "CLOCK_OUT" : "CLOCK_IN",
      occurred_at: `2026-11-${date}T${time}:00+09:00`,
      work_date: `2026-11-${date}`,
      state_after: out ? "OFF_DUTY" : "CLOCKED_IN",
      payroll_material_ref_id: id(8950 + i),
      payroll_link_status: "LINKED",
      duplicate: false,
    };
  });
}

/** The desk's own month, by the month asked for. */
export const mockOwnMonth = (page: Page, own?: OwnMonthCase) =>
  mockRoute(page, "get", "/api/v1/attendance/me/month", request => ({ status: 200, json: saeonOwnMonth(new URL(request.url()).searchParams.get("month") ?? undefined, own) }));

/** One figure of the desk's strip, by its label. */
export const stat = (page: Page, label: MessageId) =>
  page.getByLabel(t("me.attendance.stripLabel")).locator("div", { has: page.getByText(t(label), { exact: true }) });

/** The address of the board's own week, the same whatever day a spec runs on. */
export const OWN_WEEK = "?month=2026-11&week=2026-11-09";
/** What the server projects for it. */
export const OWN_WEEK_PROJECTED = 2880;
