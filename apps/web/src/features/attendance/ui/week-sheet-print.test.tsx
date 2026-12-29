// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtDateShortWeekday } from "@console/i18n/format";
import { halfLeaveText } from "../../../lib/labels";
import type { Day, DayBoard } from "../api";
import { dateText } from "../present";
import { weekSheetHtml } from "./week-sheet-print";

beforeAll(() => loadCatalog("ko"));

const DATES = ["2026-12-21", "2026-12-22", "2026-12-23", "2026-12-24", "2026-12-25", "2026-12-26", "2026-12-27"];
const work: Day["plan"] = { kind: "WORK", holiday_work: false, shift: { start: 360, end: 900, breaks: [] } };
const off: Day["plan"] = { kind: "WEEKLY_HOLIDAY", holiday_work: false };
const day = (date: string, plan: Day["plan"], rest: Partial<Day> = {}) => ({ date, plan, marks: [], ...rest }) as unknown as Day;
const board = (date: string, groups: [string, [string, Day][]][]) =>
  ({ date, groups: groups.map(([name, rows]) => ({ workplace_id: name.split(" › ")[0], name, rows: rows.map(([person, d]) => ({ employee_id: person, name: person, day: d })) })) }) as unknown as DayBoard;
const cells = (html: string, person: string) => {
  const row = html.split("<tr>").find(x => x.startsWith(`<td>${person}</td>`))!;
  return [...row.matchAll(/<td>([^<]*)<\/td>/g)].slice(1).map(([, text]) => text);
};

test("a week of one workplace has everybody once, with the hours of each day and one word for any day off", () => {
  const boards = DATES.map((date, i) => board(date, [
    ["Shop", [["Baker", day(date, i === 6 ? off : i === 4 ? { ...off, kind: "PUBLIC_HOLIDAY", shift: work.shift } : work,
      i === 0 ? { off_work: "OTHER_LEAVE" } : i === 1 ? { off_work: "ANNUAL_LEAVE" } : i === 2 ? { half_leave: ["AM"] } : i === 3 ? { half_leave: ["PM"] } : i === 5 ? { off_work: "LEAVE_OF_ABSENCE" } : {})]]],
    ["Shop › Hall", i < 3 ? [["Mover", day(date, work)]] : [["Joiner", day(date, { kind: "NO_SCHEDULE", holiday_work: false })]]],
  ]));
  const html = weekSheetHtml(boards);
  const from6 = "06:00–15:00", none = t("attendanceOverview.weekSheet.off");
  expect(cells(html, "Baker")).toEqual([none, none, `${none}\n10:30–15:00`, `06:00–10:30\n${none}`, none, none, none]);
  // Not at the workplace that day, or there without a schedule: empty, to write in.
  expect(cells(html, "Mover · Hall")).toEqual([from6, from6, from6, "", "", "", ""]);
  expect(cells(html, "Joiner · Hall")).toEqual(Array(7).fill(""));
  expect(html.match(/<tr><td>/g)).toHaveLength(3);
  // Why somebody is away is nobody's business at the wall.
  // An illness arrives as OTHER_LEAVE.
  for (const why of [t("attendanceRecords.offWork.ANNUAL_LEAVE"), t("attendanceRecords.offWork.LEAVE_OF_ABSENCE"), "OTHER_LEAVE", halfLeaveText("AM"), halfLeaveText("PM")]) expect(html).not.toContain(why);
  const week = t("common.dateRange", { from: dateText(DATES[0]!), to: dateText(DATES[6]!) });
  expect(html).toContain(`<title>${week}</title>`);
  expect(html).toContain(`>Shop ${week}</div>`);
  for (const date of DATES) expect(html).toContain(`<th scope="col">${fmtDateShortWeekday(date)}</th>`);
});

test("each break stands on a line of its own under the hours, with half of a day off only those of the other half", () => {
  const plan = (start: number, end: number, ...breaks: [number, number][]): Day["plan"] => ({ ...work, shift: { start, end, breaks: breaks.map(([from, to]) => ({ start: from, end: to })) } });
  const split = plan(420, 1200, [570, 590], [780, 1020], [1100, 1140]), night = plan(1320, 1800, [1410, 1470]);
  const html = weekSheetHtml(DATES.map((date, i) => board(date, [["Shop", [["Baker", day(date, i ? split : night, i === 2 ? { half_leave: ["PM"] } : {})]]]])));
  const rest = (time: string) => `\n${t("attendanceOverview.interval.BREAK")} ${time}`;
  const [first, second, third] = cells(html, "Baker");
  expect(first).toBe(`22:00–${t("attendancePatterns.clock.next", { time: "06:00" })}${rest("23:30–00:30")}`);
  expect(second).toBe(`07:00–20:00${rest("09:30–09:50")}${rest("13:00–17:00")}${rest("18:20–19:00")}`);
  expect(third).toBe(`07:00–11:20${rest("09:30–09:50")}\n${t("attendanceOverview.weekSheet.off")}`);
});

test("every workplace in view has a page of its own, and who moved between them is on both", () => {
  const html = weekSheetHtml(DATES.map((date, i) => board(date, [
    ["Shop", [["Baker", day(date, work)]]],
    [i < 3 ? "Shop › Hall" : "Depot", [["Mover", day(date, work)]]],
    ["Office › Desk", [["Clerk", day(date, work)]]],
  ])));
  const pages = html.split("<section>").slice(1);
  expect(pages.map(page => page.match(/aria-level="1"[^>]*>(\w+)/)![1])).toEqual(["Shop", "Office", "Depot"]);
  expect(pages.map(page => page.match(/<tr><td>/g)!.length)).toEqual([2, 1, 1]);
  expect(cells(pages[2]!, "Mover").filter(Boolean)).toHaveLength(4);
  // The one department of a workplace is no news to anybody there.
  expect(cells(pages[1]!, "Clerk").filter(Boolean)).toHaveLength(7);
});
