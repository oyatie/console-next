// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtDateShortWeekday } from "@console/i18n/format";
import { leaveKindText } from "./labels";
import { leaveDaysText } from "./pure/leave-days";

/** What an approver asked of the applicant of a request that waits. */
export type LeaveQuestion = { asked_by?: string | null; start_date?: string | null; end_date?: string | null; message?: string | null; kept: boolean };

type Leave = { leave_type: string; partial_day_period?: string | null; start_date: string; end_date: string };

export const leavePeriodText = (leave: Pick<Leave, "start_date" | "end_date">) =>
  leave.start_date === leave.end_date
    ? fmtDateShortWeekday(leave.start_date)
    : t("leave.history.period", { start: fmtDateShortWeekday(leave.start_date), end: fmtDateShortWeekday(leave.end_date) });

export const leaveText = (leave: Leave) => `${leaveKindText(leave)} · ${leavePeriodText(leave)}`;

/** The leave, and the days an approver suggested instead. */
export const movedLeaveText = (leave: Leave & { other_days?: LeaveQuestion | null }) => {
  const suggested = suggestedDaysText(leave.other_days);
  return suggested ? `${leaveText(leave)} → ${suggested}` : leaveText(leave);
};

/** Who asked for another day, in their own words where they wrote any. */
export const askedText = ({ asked_by, message }: LeaveQuestion) =>
  message ? [asked_by, message].filter(Boolean).join(": ") : asked_by && t("leave.otherDays.by", { name: asked_by });

export const suggestedDaysText = (asked: LeaveQuestion | null | undefined) =>
  asked?.start_date && asked.end_date ? leavePeriodText({ start_date: asked.start_date, end_date: asked.end_date }) : undefined;

/** An exact decimal of leave days, or a dash where the server knows none. */
export const leaveUnitsText = (units: string | null | undefined) => {
  const days = leaveDaysText(units);
  return days == null ? "—" : t("leave.balance.days", { days });
};

export const leavePlaceText = (leave: { workplace?: string | null; unit?: string | null }) =>
  [leave.workplace, leave.unit].filter(Boolean).join(" › ") || "—";
