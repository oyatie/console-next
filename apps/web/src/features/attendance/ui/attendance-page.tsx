// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, type ReactNode } from "react";
import { getRouteApi } from "@tanstack/react-router";
import { chunk } from "../../../lib/chunk-guard";
import type { ScopeKind } from "../api";
import { DayTab } from "./day-tab";
import { MonthTab } from "./month-tab";
import { IssuesTab } from "./issues-tab";
import { CloseTab } from "./close-tab";
import { OvertimeTab } from "./overtime-tab";
import styles from "./records.module.css";

const ScheduleConsoleView = lazy(() => chunk(import("./schedule-console-view")).then((m) => ({ default: m.ScheduleConsoleView })));
const ImportConsoleView = lazy(() => chunk(import("./import-console-view")).then((m) => ({ default: m.ImportConsoleView })));
const PersonCard = lazy(() => chunk(import("./person-card")).then((m) => ({ default: m.PersonCard })));
const LeaveConsoleView = lazy(() => chunk(import("./leave-console-view")).then((m) => ({ default: m.LeaveConsoleView })));

export type View = "calendar" | "types" | "crews" | "holidays" | "public";
export type Tab = "month" | "day" | "week" | "schedule" | "overtime" | "issues" | "close" | "import" | "leave";
export type AttendanceSearch = { view?: View; kind?: ScopeKind; id?: string; month?: string; tab?: Tab; date?: string; at?: string; wp?: string; unit?: string; person?: string; detail?: boolean; issues?: boolean; mark?: string; unscheduled?: boolean; row?: string; from?: string; to?: string };

const route = getRouteApi("/app/attendance");

// Each URL-selected screen keeps its own lazy export and standing-text budget.
export function AttendancePage() {
  return (
    <Suspense fallback={null}>
      <ScheduleConsoleView />
    </Suspense>
  );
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
  return (
    <Suspense fallback={null}>
      <ImportConsoleView />
    </Suspense>
  );
}

export function LeavePage() {
  return (
    <Suspense fallback={null}>
      <LeaveConsoleView />
    </Suspense>
  );
}

export function PersonPage() {
  const search = route.useSearch();
  return <AttendanceLayout>{() => <Suspense fallback={null}><PersonCard id={search.person!} month={search.month} /></Suspense>}</AttendanceLayout>;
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
