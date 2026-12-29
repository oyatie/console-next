// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtMonth } from "@console/i18n/format";
import { buttonClass } from "../../../ui/button/button-class";
import type { PayrollException } from "../api";
import { daysByMonth } from "../domain/days-by-month";
import s from "./payroll-console.module.css";

/** The ways to the days a question is about, by month: the timesheet knows whether the month is closed there, and by which lock. It has no days before a placement. */
export function DayLinks({ exc }: { exc: PayrollException }) {
  const open = Object.keys(exc.detail.overtime_open_days ?? {}).map(day => ({ from: day, to: day }));
  const uncounted = (exc.detail.uncounted_days ?? []).filter(days => !days.placed_from);
  return ([["enterDays", uncounted], ["viewDays", open]] as const).flatMap(([label, days]) => daysByMonth(days).map(({ month, from, to }) => exc.employee_id && (
    <Link key={`${label}-${month}`} to="/attendance" search={{ tab: "month", month, row: exc.employee_id, from, to }} preload={false}
      className={buttonClass("secondary", { size: "sm", className: s.nowrap })}>
      {t(`payrollRun.exceptions.${label}`, { month: fmtMonth(month) })}
    </Link>
  )));
}
