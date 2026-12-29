// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, type ReactNode } from "react";
import { getRouteApi } from "@tanstack/react-router";
import { chunk } from "../../../lib/chunk-guard";
import type { ScopeKind } from "../api";
import { useShownMonth } from "./use-shown-period";
import styles from "./records.module.css";

// A tab is a script of its own: the route asks for the one in the address while this page is still on its way.
const ScheduleConsoleView = lazy(() => chunk(import("./schedule-console-view")).then((m) => ({ default: m.ScheduleConsoleView })));
const DayTab = lazy(() => chunk(import("./day-tab")).then((m) => ({ default: m.DayTab })));
const MonthTab = lazy(() => chunk(import("./month-tab")).then((m) => ({ default: m.MonthTab })));
const PersonCard = lazy(() => chunk(import("./person-card")).then((m) => ({ default: m.PersonCard })));
const IssuesTab = lazy(() => chunk(import("./issues-tab")).then((m) => ({ default: m.IssuesTab })));
const CloseTab = lazy(() => chunk(import("./close-tab")).then((m) => ({ default: m.CloseTab })));
const OvertimeTab = lazy(() => chunk(import("./overtime-tab")).then((m) => ({ default: m.OvertimeTab })));
const ImportConsoleView = lazy(() => chunk(import("./import-console-view")).then((m) => ({ default: m.ImportConsoleView })));
const LeaveConsoleView = lazy(() => chunk(import("./leave-console-view")).then((m) => ({ default: m.LeaveConsoleView })));

export type View = "calendar" | "types" | "crews" | "holidays" | "public";
export type Tab = "month" | "day" | "week" | "schedule" | "overtime" | "issues" | "close" | "import" | "leave";
export type AttendanceSearch = { view?: View; kind?: ScopeKind; id?: string; month?: string; tab?: Tab; date?: string; at?: string; wp?: string; unit?: string; person?: string; detail?: boolean; issues?: boolean; mark?: string; unscheduled?: boolean; row?: string; from?: string; to?: string };

const route = getRouteApi("/app/attendance");

// Each URL-selected screen keeps its own lazy export and standing-text budget.
export function AttendancePage() {
  return <AttendanceLayout>{() => <ScheduleConsoleView />}</AttendanceLayout>;
}

export function MonthPage() {
  return (
    <div className={`page ${styles.boardPage}`}>
      <MonthTab />
    </div>
  );
}

export function DayPage() {
  return <AttendanceLayout>{() => <DayTab />}</AttendanceLayout>;
}

export function IssuesPage() {
  return <AttendanceLayout>{() => <IssuesTab />}</AttendanceLayout>;
}

export function ClosePage() {
  return <AttendanceLayout>{() => <CloseTab />}</AttendanceLayout>;
}

export function OvertimePage() {
  return <AttendanceLayout>{() => <OvertimeTab />}</AttendanceLayout>;
}

export function ImportPage() {
  return <ImportConsoleView />;
}

export function LeavePage() {
  return <LeaveConsoleView />;
}

export function PersonPage() {
  const { person } = route.useSearch();
  const month = useShownMonth();
  return <AttendanceLayout>{() => <PersonCard id={person!} month={month} />}</AttendanceLayout>;
}

function AttendanceLayout({ children }: { children: () => ReactNode }) {
  const search = route.useSearch();
  const board = !search.person && ((search.tab ?? "month") === "month" || search.tab === "day");
  return (
    <div className={board ? `page ${styles.boardPage}` : undefined}>
      {children()}
    </div>
  );
}
