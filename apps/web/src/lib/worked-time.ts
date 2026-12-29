// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtMinutes, fmtNumber } from "@console/i18n/format";

type TimeKind = "overtime" | "night" | "holiday";
/** Whole minutes; a statement of an older release has hours alone, with two decimals. */
export type WorkedTime = { [K in `${TimeKind}_${"minutes" | "hours"}`]?: number | null };

/** What kind of work a pay code names. shortcut: codes are free text and any other word names none, until pay items carry their kind. */
const kinds = new Map<string, TimeKind>([["overtime", "overtime"], ["extended", "overtime"], ["night", "night"], ["holiday", "holiday"]]);

/** The overtime, night and holiday work of a period in words; with `month`, the overtime names the month it is of. */
function workedTime(time: WorkedTime, month?: string): [TimeKind, string][] {
  // Two decimals are exact to the minute.
  const minutes = (kind: "night" | "holiday") => time[`${kind}_minutes`] ?? Math.round((time[`${kind}_hours`] ?? 0) * 60);
  const [night, holiday] = [minutes("night"), minutes("holiday")];
  const { overtime_minutes: overtime, overtime_hours: hours } = time;
  const words: [TimeKind, string][] = [
    ["overtime", overtime ? t(month ? "payroll.run.overtimeTimeDetail" : "payslip.item.overtimeTime", { time: fmtMinutes(overtime), month })
      : hours ? (month ? t("payroll.run.overtimeDetail", { hours, month }) : t("payslip.item.overtimeHours", { hours: fmtNumber(hours) })) : ""],
    ["night", night ? t("payslip.item.nightTime", { time: fmtMinutes(night) }) : ""],
    ["holiday", holiday ? t("payslip.item.holidayTime", { time: fmtMinutes(holiday) }) : ""],
  ];
  return words.filter(([, text]) => text);
}

/**
 * Where each kind of work stands: `beside` the first line whose codes name it, else on a row of its own. `lines` has the
 * codes of each line that pays a premium, and none for any other. A row says that its work has no amount of its own only
 * where every premium names its kind, as another one may be for it.
 */
export function placeTime(lines: readonly (readonly string[])[], time: WorkedTime, month?: string) {
  const named = lines.map(codes => codes.map(code => kinds.get(code.toLowerCase())));
  const at = (kind: TimeKind) => named.findIndex(line => line.includes(kind));
  const detail = named.some(line => line.includes(undefined)) ? undefined : t("payslip.item.noAmount");
  return {
    beside: lines.map((_, index) => workedTime(time, month).flatMap(([kind, words]) => (at(kind) === index ? [words] : []))),
    rows: workedTime(time).flatMap(([kind, label]) => (at(kind) < 0 ? [{ key: label, label, detail, amount: "—" }] : [])),
  };
}
