// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { ApiError, type Calendar, type ScheduleDay, type ScheduleTree } from "../api";
import { clockText, dateText, monthText, spanText } from "../present";
import { CalendarView } from "./calendar-view";

const read = vi.hoisted(() => ({ calendar: undefined as unknown, error: null as unknown }));
vi.mock("@tanstack/react-query", async original => ({ ...await original<typeof import("@tanstack/react-query")>(), useQuery: (options: object) => {
  const month = JSON.stringify(options).includes("schedule/calendar");
  const error = month ? read.error : null;
  return { isPending: false, isFetched: true, isSuccess: !error, error, data: error ? undefined : month ? read.calendar : { items: [] } };
} }));
vi.mock("./scope-tree", () => ({ ScopeTree: ({ tree }: { tree: ScheduleTree }) => <nav>{tree.nodes.map(n => n.name)}</nav> }));
vi.mock("@tanstack/react-router", () => ({ useLocation: () => "entry", getRouteApi: () => ({ useSearch: () => ({ month: "2027-01" }) }), Link: ({ children }: { children: ReactNode }) => <span>{children}</span> }));
beforeAll(() => loadCatalog("ko"));

const tree = { date: "2026-12-27", nodes: [{ id: "shop", kind: "WORKPLACE", name: "Shop", people: 3, unscheduled: 0 }], people_total: 3, people_unscheduled: 0, holidays_loaded: true } as unknown as ScheduleTree;
const shift = { start: 540, end: 1080, breaks: [], minutes: 540, night_minutes: 0 };
const work = (date: string): ScheduleDay => ({ date, kind: "WORK", shift } as unknown as ScheduleDay);
const calendar = (scope_kind: Calendar["scope_kind"], days: ScheduleDay[]) =>
  ({ scope_kind, scope_id: "x", scope_name: "Scope", month: "2027-01", stack: [], upcoming: [], holidays_loaded: true, days }) as Calendar;
const none = () => {};
const view = (kind: Calendar["scope_kind"]) => renderToStaticMarkup(<CalendarView consoleMode tree={tree} search={{ month: "2027-01", kind, id: "x" }} onScope={none} onMonth={none} onAssign={none} onCancel={none} onAddPattern={none} />);

test("a person who does not work here that month leaves the teams, the month and a way on", () => {
  read.error = new ApiError(404, "scope_not_found", "");
  const html = view("PERSON");
  expect(html).toContain("<nav>Shop</nav>");
  expect(html).toContain(t("attendanceSchedule.calendar.notEmployed"));
  expect(html).toContain(monthText("2027-01"));
  expect(html).toContain(t("attendanceSchedule.calendar.toScope", { scope: "Shop" }));
  expect(html).toContain(t("attendanceRecords.toolbar.prevMonth"));
});

test("every working day prints its hours, and a month with shifts is never said to have no schedule", () => {
  read.error = null;
  read.calendar = calendar("WORKPLACE", [work("2027-01-04"), work("2027-01-05")]);
  const says = t("attendanceSchedule.calendar.noSchedule", { scope: "Scope" });
  expect(view("WORKPLACE").split(spanText(shift))).toHaveLength(3);
  expect(view("WORKPLACE")).not.toContain(says);
  read.calendar = calendar("WORKPLACE", [{ date: "2027-01-04", kind: "NO_SCHEDULE" } as ScheduleDay]);
  expect(view("WORKPLACE")).toContain(says);
  read.calendar = calendar("PERSON", []);
  expect(view("PERSON")).not.toContain(says);
  expect(view("PERSON")).toContain("<strong>Scope </strong>");
});

test("a shop whose people have plans of their own says how many work each day, and asks for no schedule", () => {
  read.error = null;
  const own = (date: string, working?: number, kind = "NO_SCHEDULE") => ({ date, kind, working }) as ScheduleDay;
  const count = (n: number) => t("attendanceSchedule.calendar.working", { count: n });
  const no = t("attendance.dayKind.NO_SCHEDULE");
  read.calendar = calendar("WORKPLACE", [own("2027-01-04", 12), own("2027-01-05", 0), own("2027-01-06")]);
  const html = view("WORKPLACE");
  expect(html).toContain(count(12));
  expect(html).toContain(count(0));
  // Only the day on which nobody has a plan.
  expect(html.split(no)).toHaveLength(2);
  expect(html).not.toContain(t("attendanceSchedule.calendar.noSchedule", { scope: "Scope" }));
  // A day off counts only who works.
  read.calendar = calendar("WORKPLACE", [own("2027-01-09", 0, "REST_DAY"), own("2027-01-10", 2, "WEEKLY_HOLIDAY")]);
  const shop = view("WORKPLACE");
  expect(shop).toContain(count(2));
  expect(shop).not.toContain(count(0));
});

const at = (start: number, people: number, end = start + 540) => ({ start, end, people });
const starting = (start: number, people: number) => `>${clockText(start)} ${people}<`;
test.each<[string, NonNullable<ScheduleDay["shifts"]>, () => string[]]>([
  ["whose people all work its hours prints them", [at(540, 6)], () => [spanText(shift)]],
  ["whose people all work other hours prints theirs", [at(420, 6)], () => [spanText(at(420, 6))]],
  ["whose people work three shifts says how many start each", [at(420, 2), at(900, 2), at(1380, 2)], () => [starting(420, 2), starting(900, 2), starting(1380, 2)]],
  ["whose people start together and leave at two times", [at(540, 4), at(540, 2, 900)], () => []],
  ["whose people work four shifts", [at(0, 1), at(420, 2), at(900, 2), at(1380, 1)], () => []],
  ["whose people are all off", [], () => []],
])("a shop with its own schedule %s", (_, shifts, expected) => {
  read.error = null;
  const people = shifts.reduce((n, s) => n + s.people, 0);
  read.calendar = calendar("WORKPLACE", [{ ...work("2027-01-04"), slot_code: "Q", working: people, shifts }]);
  const html = view("WORKPLACE");
  expect(html).toContain(t("attendanceSchedule.calendar.working", { count: people }));
  const printed = [spanText(shift), spanText(at(420, 6)), ...[0, 420, 540, 900, 1380].flatMap(start => [1, 2, 4].map(n => starting(start, n)))].filter(words => html.includes(words));
  expect(printed).toEqual(expected());
  // The name its rotation gives the day goes with its own hours.
  expect(html.includes(">Q<")).toBe(expected()[0] === spanText(shift));
});

test("a public holiday is named in the month of a shop without a schedule", () => {
  read.error = null;
  read.calendar = calendar("WORKPLACE", [{ date: "2027-01-01", kind: "NO_SCHEDULE", holiday_name: "New Year", working: 0 } as ScheduleDay]);
  const html = view("WORKPLACE");
  expect(html).toContain(`${dateText("2027-01-01")} New Year`);
  expect(html).not.toContain(t("attendanceSchedule.monthHolidays.none"));
  expect(html).not.toContain(t("attendanceSchedule.calendar.working", { count: 0 }));
  // A day off is listed under the holiday it falls on, and so is a day of a rotation that works on holidays.
  for (const [date, kind] of [["2027-01-02", "REST_DAY"], ["2027-01-03", "WEEKLY_HOLIDAY"], ["2027-01-04", "WORK"]] as const) {
    read.calendar = calendar("WORKPLACE", [{ date, kind, holiday_name: "Founding day" } as ScheduleDay]);
    expect(view("WORKPLACE")).toContain(`${dateText(date)} Founding day`);
  }
});
