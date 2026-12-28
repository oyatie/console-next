// SPDX-License-Identifier: LicenseRef-Proprietary
import { createElement, Fragment } from "react";
import { getRouteApi, lazyRouteComponent } from "@tanstack/react-router";
import { screen } from "./app";
import { tabs } from "./attendance-tabs";
import { useQuery } from "@tanstack/react-query";
import { Ahead } from "../lib/react/part";
import { myAccessQuery } from "../reference/authz/api";
import { accessRefusal } from "../reference/authz/domain/access";
import { operationAccess } from "../reference/authz/domain/operation-access";

// Keep schedule admission and the operation catalog out of the sign-in bundle.
const attendance = getRouteApi("/app/attendance");
const load = () => import("../features/attendance/ui/attendance-page");
const others = Object.values(tabs);
const Schedule = lazyRouteComponent(screen(load), "AttendancePage");
const ScopedMonth = lazyRouteComponent(screen(() => import("../features/attendance/ui/scoped-month")), "ScopedMonth");
const Month = lazyRouteComponent(screen(load), "MonthPage");
const Day = lazyRouteComponent(screen(load), "DayPage");
const Person = lazyRouteComponent(screen(load), "PersonPage");
const Issues = lazyRouteComponent(screen(load), "IssuesPage");
const Close = lazyRouteComponent(screen(load), "ClosePage");
const Overtime = lazyRouteComponent(screen(load), "OvertimePage");
const Import = lazyRouteComponent(screen(load), "ImportPage");
const Leave = lazyRouteComponent(screen(load), "LeavePage");

export function AttendanceScreen() {
  const search = attendance.useSearch();
  const access = useQuery(myAccessQuery);
  if (!access.data) return null;
  if (accessRefusal(access.data, operationAccess["GET /api/v1/attendance/schedule/tree"])) return createElement(ScopedMonth);
  const Tab = search.person ? Person : search.tab === "leave" ? Leave : search.tab === "import" ? Import : search.tab === "issues" ? Issues : search.tab === "close" ? Close : (search.tab === "overtime" || search.tab === "week") ? Overtime : search.tab === "schedule" ? Schedule : search.tab === "day" ? Day : Month;
  return createElement(Fragment, null, createElement(Tab), createElement(Ahead, { of: others }));
}
