// SPDX-License-Identifier: LicenseRef-Proprietary
// The approved board's month for the hero: Tuesday 10 November 2026 at 09:12, a week heading for 48 of 52 hours.
import type { Page } from "@playwright/test";
import type { components } from "@console/api";
import { t } from "@console/i18n";
import { id } from "./fixtures";
import { mockRoute } from "./route";
import { saeonHeroUser, saeonUniverse } from "./saeon";

type S = components["schemas"];
type Day = S["OwnAttendanceMonth"]["days"][number];

export const OWN_MONTH_NOW = new Date("2026-11-10T09:12:00+09:00");
const TODAY = "2026-11-10";
const SHIFT = { start: 480, end: 1020, breaks: [{ start: 720, end: 780 }] };
const DAY_MS = 86_400_000;
const words = saeonUniverse.ownMonth;

const times = (start: number, end: number): S["OwnAttendanceEntry"] => ({ kind: "TIMES", segments: [{ start, end }] });
const RECORDS: Record<string, Partial<Day>> = {
  "2026-11-02": { entry: times(475, 1081), worked_minutes: 480 },
  "2026-11-03": { entry: times(478, 1140), worked_minutes: 600, approved_minutes: 120 },
  "2026-11-05": { entry: times(476, 1143), worked_minutes: 600, approved_minutes: 120 },
  "2026-11-06": { entry: times(478, 1110), worked_minutes: 480, waiting_minutes: 90, marks: ["UNAPPROVED_EXCESS"] },
  "2026-11-09": { entry: times(475, 1148), worked_minutes: 600, approved_minutes: 120 },
  "2026-11-10": { entry: { kind: "CLOCK_IN_ONLY", segments: [{ start: 472, end: 472 }] }, marks: ["MISSING_OUT"] },
  "2026-11-12": { planned_overtime_minutes: 120, expected_minutes: 600 },
  "2026-11-14": { planned_overtime_minutes: 240, expected_minutes: 240 },
  "2026-11-17": { plan: { kind: "CONTRACTUAL_HOLIDAY", holiday_work: false, holiday_name: words.holidayName } },
};

function day(date: string): Day {
  const weekday = new Date(`${date}T00:00:00Z`).getUTCDay();
  const works = weekday % 6 !== 0;
  const own = RECORDS[date];
  const plan: Day["plan"] = own?.plan ?? { kind: works ? "WORK" : weekday ? "REST_DAY" : "WEEKLY_HOLIDAY", holiday_work: false, ...(works ? { shift: SHIFT } : {}) };
  const past = date < TODAY;
  return {
    date,
    plan,
    expected_minutes: !past && plan.kind === "WORK" ? 480 : 0,
    approved_minutes: 0,
    planned_overtime_minutes: 0,
    waiting_minutes: 0,
    marks: [],
    ...(past && plan.kind === "WORK" ? { entry: times(479, 1022), worked_minutes: 480 } : {}),
    ...own,
  };
}

const iso = (ms: number) => new Date(ms).toISOString().slice(0, 10);

/** `month` in whole weeks, counted from the days as the server counts them; the overtime and corrections are November's. */
function saeonOwnMonth(month = "2026-11"): S["OwnAttendanceMonth"] {
  const first = Date.parse(`${month}-01T00:00:00Z`);
  const last = Date.UTC(Number(month.slice(0, 4)), Number(month.slice(5, 7)), 0);
  const days: Day[] = [];
  for (let at = first - ((new Date(first).getUTCDay() + 6) % 7) * DAY_MS; at <= last || new Date(at).getUTCDay() !== 1; at += DAY_MS) days.push(day(iso(at)));
  const weeks = Array.from({ length: days.length / 7 }, (_, n) => {
    const week = days.slice(n * 7, n * 7 + 7);
    const worked = week.reduce((sum, d) => sum + (d.worked_minutes ?? 0), 0);
    const projected = worked + week.reduce((sum, d) => sum + d.expected_minutes, 0);
    return { week_start: week[0]!.date, worked_minutes: worked, projected_minutes: projected, standard_minutes: 2400, limit_minutes: 3120, tone: projected >= 2880 ? ("WARN" as const) : ("OK" as const) };
  });
  if (month !== "2026-11") return { month, days, weeks, overtime: [], corrections: [] };
  const decided = (date: string, status: "APPROVED" | "REJECTED", from: number, to: number, on: string, reason: string) =>
    ({ date, status, from_minutes: from, to_minutes: to, minutes: to - from, reason, decided_at: `${on}T10:00:00+09:00` });
  return {
    month,
    days,
    weeks,
    overtime: [
      { date: "2026-11-06", status: "WAITING", from_minutes: 1020, to_minutes: 1110, minutes: 90 },
      decided("2026-11-14", "APPROVED", 480, 720, "2026-11-09", words.approvedReason),
      decided("2026-11-12", "APPROVED", 1020, 1140, "2026-11-09", words.approvedReason),
      decided("2026-11-09", "APPROVED", 1020, 1140, "2026-11-06", words.approvedReason),
      decided("2026-11-02", "REJECTED", 1020, 1080, "2026-11-04", words.refusedReason),
    ],
    corrections: [{ date: "2026-11-03", before: times(478, 1180), after: times(478, 1140), reason: words.correctedReason, corrected_at: "2026-11-05T09:00:00+09:00" }],
  };
}

/** The hero's clock records behind that month, newest first. */
export function saeonOwnClockRecords(): S["EmployeeAttendanceRecord"][] {
  const hero = saeonHeroUser();
  const clocks: readonly [string, string][] = [["10", "07:52"], ["09", "19:08"], ["09", "07:55"], ["06", "18:30"], ["06", "07:58"], ["05", "19:03"], ["05", "07:56"], ["04", "17:02"]];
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
export const mockOwnMonth = (page: Page) =>
  mockRoute(page, "get", "/api/v1/attendance/me/month", request => ({ status: 200, json: saeonOwnMonth(new URL(request.url()).searchParams.get("month") ?? undefined) }));

/** The grant that lets the hero clock in and out from the console. */
export const ownClockGrant = (): S["AccessEffectiveEntry"] => ({
  grant_id: id(8990),
  role_id: id(8991),
  role_name_ko: t("me.attendance.title"),
  domain: "attendance",
  level: "edit",
  enforcement: "ENFORCED",
  valid_from: "2026-01-01T00:00:00Z",
  scope: { kind: "DEPARTMENT", node_id: id(8992), include_descendants: false },
  caveats: [],
});
