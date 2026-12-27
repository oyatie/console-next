// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { GridCellBadge, type DayColumn } from "../../../ui/person-day-grid/person-day-grid";
import type { GridRow } from "../api";
import { GLYPH, declaredText, hours } from "../domain/day";
import { totals } from "../domain/buckets";
import { cellOn } from "../domain/grid";
import { weekdayText } from "../present";

const HOLIDAY = new Set(["PUBLIC_HOLIDAY", "SUBSTITUTE_HOLIDAY", "ELECTION_DAY", "LABOR_DAY", "CONTRACTUAL_HOLIDAY"]);
const REST = new Set(["WEEKLY_HOLIDAY", "REST_DAY"]);
/** Whether the day is a rest day or a holiday of this person's. */
export const toneOf = ({ plan_kind: kind }: { plan_kind: string }) => HOLIDAY.has(kind) ? "holiday" as const : REST.has(kind) ? "rest" as const : undefined;

/** A day cell drawn from what the grid sends; a work day of approved annual leave shows the leave badge. */
export function consoleCellContent(cell: GridRow["cells"][number]) {
  const marks = cell.marks ?? [];
  // Hours without clock times show as typed ("8h", "8h+2"); a missing schedule does not block them.
  const declared = cell.entry_kind === "DECLARED" ? cell.declared : undefined;
  if (marks.length > 0) {
    if (marks.includes("NO_RECORD") || marks.includes("MISSING_OUT") || (marks.includes("NO_SCHEDULE") && !declared)) {
      return <GridCellBadge tone="blocking">{GLYPH.danger}</GridCellBadge>;
    }
    if (marks.includes("UNAPPROVED_EXCESS")) {
      const ot = declared ? declaredText(declared) : cell.unrecognised > 0 ? `+${hours(cell.unrecognised)}` : (GLYPH.warn ?? "◆");
      return <GridCellBadge tone="unapproved">{ot}</GridCellBadge>;
    }
    if (marks.includes("WORK_ON_REST_DAY")) {
      return <GridCellBadge tone="unapproved">{declared ? declaredText(declared) : t("attendance.monthConsole.grid.badge.holidayWork")}</GridCellBadge>;
    }
    if (marks.includes("ABSENT")) {
      return <GridCellBadge tone="absent">{t("attendanceRecords.cell.ABSENT")}</GridCellBadge>;
    }
    if (marks.includes("LATE")) {
      return <GridCellBadge tone="late">{t("attendance.monthConsole.grid.badge.late")}</GridCellBadge>;
    }
    if (marks.includes("EARLY_OUT")) {
      return <GridCellBadge tone="late">{t("attendance.monthConsole.grid.badge.earlyOut")}</GridCellBadge>;
    }
    if (marks.includes("AWAY")) {
      return <GridCellBadge tone="late">{t("attendance.monthConsole.grid.badge.away")}</GridCellBadge>;
    }
  }

  if (cell.plan_kind !== "WORK" && cell.plan_kind !== "NO_SCHEDULE") {
    return cell.recognised > 0
      ? <GridCellBadge tone="holiday">{declared ? declaredText(declared) : t("attendance.monthConsole.grid.badge.holidayWork")}</GridCellBadge>
      : null;
  }
  if (declared) {
    const text = declaredText(declared);
    return totals(declared).overtime ? <GridCellBadge tone="overtime">{text}</GridCellBadge> : text;
  }

  if (!cell.entry_kind && cell.off_work === "ANNUAL_LEAVE") {
    return <GridCellBadge tone="annual">{t("attendanceRecords.cell.ANNUAL_LEAVE")}</GridCellBadge>;
  }

  // Four hours after a half of leave are a whole day's work, so the badge says why there are no more.
  if (cell.half_leave && cell.recognised < 480 && (!cell.entry_kind || cell.entry_kind === "TIMES")) {
    return <GridCellBadge tone="half">{t("leave.type.halfMark")}</GridCellBadge>;
  }

  switch (cell.entry_kind) {
    case "TIMES": {
      if (cell.recognised > 480) {
        const overtimeLabel = `+${hours(cell.recognised - 480)}`;
        return <GridCellBadge tone="overtime">{overtimeLabel}</GridCellBadge>;
      }
      if (cell.recognised === 480) {
        return <GridCellBadge tone="dot">·</GridCellBadge>;
      }
      return cell.recognised > 0 ? hours(cell.recognised) : null;
    }
    case "ABSENT":
      return <GridCellBadge tone="absent">{t("attendanceRecords.cell.ABSENT")}</GridCellBadge>;
    case "OUTSIDE_WORK":
      return <GridCellBadge tone="overtime">{t("attendanceRecords.cell.OUTSIDE_WORK")}</GridCellBadge>;
    case "BUSINESS_TRIP":
      return <GridCellBadge tone="overtime">{t("attendanceRecords.cell.BUSINESS_TRIP")}</GridCellBadge>;
    case "CLOCK_IN_ONLY":
      return <GridCellBadge tone="blocking">{GLYPH.danger}</GridCellBadge>;
    default:
      return null;
  }
}

/** A cell whose text has more than four characters ("10:30", "+2:30"), or more than three on a badge ("8h+2"). */
export const isWideCell = ({ declared, entry_kind, recognised, unrecognised }: GridRow["cells"][number]) =>
  entry_kind === "DECLARED" && declared ? declaredText(declared).length > 3 : [recognised - 480, unrecognised].some((extra) => extra > 0 && extra % 60 > 0);

/** The day columns. A title speaks for everybody: a holiday of anyone's names itself, a rest day only once it is one for all. */
export const dayColumns = (days: readonly string[], rows: readonly GridRow[]): DayColumn[] => days.map((d) => {
  const tones = rows.flatMap((r) => { const cell = cellOn(r, d); return cell ? [toneOf(cell)] : []; });
  const tone = tones.includes("holiday") ? "holiday" : tones.length > 0 && tones.every(Boolean) ? "rest" : undefined;
  return { key: d, label: Number(d.slice(8)), sub: tone === "holiday" ? t("attendanceRecords.grid.holidayShort") : weekdayText(d), tone };
});
