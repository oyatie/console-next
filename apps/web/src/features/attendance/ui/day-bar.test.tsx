// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { Day } from "../api";
import { DayBar, DayBars, DayHours } from "./day-bar";

beforeAll(() => loadCatalog("ko"));
const day = (start: number, end: number) => ({ date: "2026-10-04", plan: { kind: "WORK", holiday_work: false, shift: { start, end, breaks: [] } }, marks: [], recognition: { recorded: 0, recognised: 0, regular: 0, approved: 0, early_unrecognised: 0, late_unrecognised: 0, late_in: 0, early_out: 0, away: 0, approval_unused: 0 } }) as Day;
test("a board uses one axis including night work, one legend and a table of every span", () => {
  const days = [day(480, 1020), day(1320, 1800)];
  const html = renderToStaticMarkup(<DayBars days={days} labels={["주간직원", "야간직원"]}>{days.map((d, i) => <DayBar key={i} day={d} />)}</DayBars>);
  const boxes = [...html.matchAll(/viewBox="([^"]+ 20)"/g)].map(m => m[1]);
  expect(boxes).toHaveLength(2);
  expect(new Set(boxes).size).toBe(1);
  expect(html.match(/<table/g)).toHaveLength(1);
  expect(html).toContain("예정");
  expect(html).toContain("기록");
  expect(html).toContain("인정");
  expect(html).toContain("야간직원");
  expect(html).toContain("06:00 (+1)");
});
test("clock-in without a plan is included in the shared axis and the text table", () => {
  const d = { ...day(480, 1020), plan: { kind: "NO_SCHEDULE", holiday_work: false }, entry: { kind: "CLOCK_IN_ONLY", segments: [{ start: 1320, end: 1320 }] } } as Day;
  const html = renderToStaticMarkup(<DayBars days={[d]} labels={["직원"]}><DayBar day={d} /></DayBars>);
  expect(html).toContain("22:00");
  expect(html).toContain("퇴근 미기록");
  expect(html).not.toContain("NaN");
});

test("served intervals exclude confirmed non-work from recognition bars", () => {
  const d = { ...day(540, 1080), entry: { kind: "TIMES", segments: [{ start: 540, end: 1200 }] },
    intervals: [{ start: 540, end: 1080, minutes: 540, category: "WORK", recognised: true, reason_code: "SCHEDULED_WORK", rule_version: "ATTENDANCE_RECOGNITION_V1" },
      { start: 1080, end: 1200, minutes: 120, category: "NOT_WORK", recognised: false, reason_code: "CONFIRMED_NOT_WORK", rule_version: "ATTENDANCE_RECOGNITION_V1" }],
  } as unknown as Day;
  const html = renderToStaticMarkup(<DayBars days={[d]} labels={["직원"]}><DayBar day={d} /></DayBars>);
  expect(html).toContain("09:00–18:00</td>");
  expect(html).not.toContain("09:00–20:00</td></tr>");
});

test("a non-work total alone never guesses the location of recognised intervals", () => {
  const d = { ...day(540, 1080), entry: { kind: "TIMES", segments: [{ start: 540, end: 1200 }] },
    recognition: { ...day(540, 1080).recognition, recognised: 540, not_work: 120 },
  } as Day;
  const html = renderToStaticMarkup(<DayBars days={[d]} labels={["직원"]}><DayBar day={d} /></DayBars>);
  expect(html).toContain('data-label="인정" title="없음"');
});

const words = (d: Day) => renderToStaticMarkup(<DayHours day={d} />).replace(/<svg.*?<\/svg>/gs, "").replace(/<[^>]+>/g, "|").split("|").map(w => w.trim()).filter(Boolean);
test.each<[string, Partial<Day>, () => string[]]>([
  ["the scheduled hours", {}, () => [t("uiShiftBar.scheduled"), "09:00–18:00"]],
  ["under them the recorded ones", { entry: { kind: "TIMES", segments: [{ start: 535, end: 1090 }] } as Day["entry"] }, () => [t("uiShiftBar.scheduled"), "09:00–18:00", t("uiShiftBar.recorded"), "08:55–18:10"]],
  ["the leave in their place", { off_work: "ANNUAL_LEAVE" }, () => [t("uiShiftBar.scheduled"), t("attendanceRecords.offWork.ANNUAL_LEAVE")]],
  ["the half taken as leave", { half_leave: ["AM"] }, () => [t("uiShiftBar.scheduled"), `09:00–18:00 · ${t("leave.type.halfAm")}`]],
  ["an open clock-in", { entry: { kind: "CLOCK_IN_ONLY", segments: [{ start: 537, end: 537 }] } as Day["entry"] }, () => [t("uiShiftBar.scheduled"), "09:00–18:00", t("uiShiftBar.recorded"), "08:57–"]],
  ["no clock-in where the row's mark tells it", { marks: ["MISSING_OUT"], entry: { kind: "CLOCK_IN_ONLY", segments: [{ start: 537, end: 537 }] } as Day["entry"] }, () => [t("uiShiftBar.scheduled"), "09:00–18:00"]],
  ["the day off", { plan: { kind: "WEEKLY_HOLIDAY", holiday_work: false } }, () => [t("uiShiftBar.scheduled"), t("attendance.dayKind.WEEKLY_HOLIDAY")]],
  ["nothing for a missing schedule, which the row marks", { plan: { kind: "NO_SCHEDULE", holiday_work: false }, marks: ["NO_SCHEDULE"] }, () => []],
  ["that there is no schedule yet, where no mark says so", { plan: { kind: "NO_SCHEDULE", holiday_work: false } }, () => [t("uiShiftBar.scheduled"), t("attendance.dayKind.NO_SCHEDULE")]],
])("the bar's words say %s", (_, rest, expected) => {
  expect(words({ ...day(540, 1080), ...rest } as Day)).toEqual(expected());
});

afterEach(() => vi.useRealTimers());
test.each([["2026-10-04", 443], ["2026-10-05", 0]])("on %s a clock-in of the 4th without a clock-out covers %d minutes", (today, minutes) => {
  vi.useFakeTimers({ now: new Date(`${today}T14:20:00+09:00`) });
  const d = { ...day(420, 900), entry: { kind: "CLOCK_IN_ONLY", segments: [{ start: 417, end: 417 }] } } as Day;
  expect(renderToStaticMarkup(<DayBar day={d} />)).toMatch(new RegExp(`x="417"[^>]* width="${minutes}"`));
});
