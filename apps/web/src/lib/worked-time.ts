// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtMinutes, fmtNumber } from "@console/i18n/format";

type TimeKind = "overtime" | "night" | "holiday";
/** Whole minutes; a statement of an older release has hours alone, with two decimals. */
export type WorkedTime = { [K in `${TimeKind}_${"minutes" | "hours"}`]?: number | null };

/** The overtime, night and holiday work of a period in words; with `month`, the overtime names the month it is of. */
export function workedTime(time: WorkedTime, month?: string): string[] {
  // Two decimals are exact to the minute.
  const minutes = (kind: "night" | "holiday") => time[`${kind}_minutes`] ?? Math.round((time[`${kind}_hours`] ?? 0) * 60);
  const [night, holiday] = [minutes("night"), minutes("holiday")];
  const { overtime_minutes: overtime, overtime_hours: hours } = time;
  return [
    overtime ? t(month ? "payroll.run.overtimeTimeDetail" : "payslip.item.overtimeTime", { time: fmtMinutes(overtime), month })
      : hours ? (month ? t("payroll.run.overtimeDetail", { hours, month }) : t("payslip.item.overtimeHours", { hours: fmtNumber(hours) })) : "",
    night ? t("payslip.item.nightTime", { time: fmtMinutes(night) }) : "",
    holiday ? t("payslip.item.holidayTime", { time: fmtMinutes(holiday) }) : "",
  ].filter(Boolean);
}

/** Work that no premium pays has a line of its own: the pay states no amount for it, which says neither 0 won nor that it is settled. */
export const unpaidTimeRows = (time: WorkedTime) =>
  workedTime(time).map(label => ({ key: label, label, detail: t("payslip.item.noAmount"), amount: "—" }));
