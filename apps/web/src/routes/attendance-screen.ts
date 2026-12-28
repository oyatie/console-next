// SPDX-License-Identifier: LicenseRef-Proprietary
import { createElement, Fragment } from "react";
import { getRouteApi, lazyRouteComponent } from "@tanstack/react-router";
import { screen } from "./app";
import { tabs } from "./attendance-tabs";
import { useQuery } from "@tanstack/react-query";
import { localChunk } from "../lib/chunk-guard";
import { Ahead } from "../lib/react/part";
import { whenSignedIn } from "../lib/react/session";
import { myAccessQuery } from "../reference/authz/api";
import { accessRefusal } from "../reference/authz/domain/access";
import { operationAccess } from "../reference/authz/domain/operation-access";

// Keep schedule admission and the operation catalog out of the sign-in bundle.
const attendance = getRouteApi("/app/attendance");
const load = () => import("../features/attendance/ui/attendance-page");
// Asked for once somebody is signed in, beside the access read and not after it: on a cold visit the answer would hold
// about 130 files back. A reader of one part of the company needs 35 of them. A file lost here is asked for again when
// the page is drawn.
whenSignedIn(() => void localChunk(load()).catch(() => undefined));
const others = Object.values(tabs);
const Schedule = lazyRouteComponent(screen(load), "AttendancePage");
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
  // Whoever has only a team reads its month, its days and its people; the other pages are about whole workplaces.
  if (accessRefusal(access.data, operationAccess["GET /api/v1/attendance/schedule/tree"])) return createElement(search.person ? Person : search.tab === "day" ? Day : Month);
  const Tab = search.person ? Person : search.tab === "leave" ? Leave : search.tab === "import" ? Import : search.tab === "issues" ? Issues : search.tab === "close" ? Close : (search.tab === "overtime" || search.tab === "week") ? Overtime : search.tab === "schedule" ? Schedule : search.tab === "day" ? Day : Month;
  return createElement(Fragment, null, createElement(Tab), createElement(Ahead, { of: others }));
}
