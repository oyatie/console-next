// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { ApiError, type Calendar, type ScheduleDay, type ScheduleTree } from "../api";
import { monthText, spanText } from "../present";
import { CalendarView } from "./calendar-view";

const read = vi.hoisted(() => ({ calendar: undefined as unknown, error: null as unknown }));
vi.mock("@tanstack/react-query", async original => ({ ...await original<typeof import("@tanstack/react-query")>(), useQuery: (options: object) => {
  const month = JSON.stringify(options).includes("schedule/calendar");
  const error = month ? read.error : null;
  return { isPending: false, isFetched: true, isSuccess: !error, error, data: error ? undefined : month ? read.calendar : { items: [] } };
} }));
vi.mock("./scope-tree", () => ({ ScopeTree: ({ tree }: { tree: ScheduleTree }) => <nav>{tree.nodes.map(n => n.name)}</nav> }));
vi.mock("@tanstack/react-router", () => ({ Link: ({ children }: { children: ReactNode }) => <span>{children}</span> }));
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
