// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtDateShortWeekday } from "@console/i18n/format";
import { leaveDaysText } from "./pure/leave-days";

type Leave = { leave_type: string; partial_day_period?: string | null; start_date: string; end_date: string };

export const leaveKindText = (leave: Pick<Leave, "leave_type" | "partial_day_period">) =>
  t(leave.leave_type !== "half_day" ? "leave.type.annual" : leave.partial_day_period === "pm" ? "leave.type.halfPm" : "leave.type.halfAm");

export const leavePeriodText = (leave: Pick<Leave, "start_date" | "end_date">) =>
  leave.start_date === leave.end_date
    ? fmtDateShortWeekday(leave.start_date)
    : t("leave.history.period", { start: fmtDateShortWeekday(leave.start_date), end: fmtDateShortWeekday(leave.end_date) });

export const leaveText = (leave: Leave) => `${leaveKindText(leave)} · ${leavePeriodText(leave)}`;

/** An exact decimal of leave days, or a dash where the server knows none. */
export const leaveUnitsText = (units: string | null | undefined) => {
  const days = leaveDaysText(units);
  return days == null ? "—" : t("leave.balance.days", { days });
};

export const leavePlaceText = (leave: { workplace?: string | null; unit?: string | null }) =>
  [leave.workplace, leave.unit].filter(Boolean).join(" › ") || "—";
