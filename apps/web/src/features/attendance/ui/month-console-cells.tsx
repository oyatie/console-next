// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { GridCellBadge, type DayColumn } from "../../../ui/person-day-grid/person-day-grid";
import type { GridRow } from "../api";
import { GLYPH, declaredText, hours, startText } from "../domain/day";
import { totals } from "../domain/buckets";
import { cellOn, columnTone } from "../domain/grid";
import { weekdayText } from "../present";

type Cell = GridRow["cells"][number];

/** When somebody at work came in, "8-"; once the clock-out is missed the cell's mark says so. */
export const cameIn = (cell: Cell) => cell.entry_kind === "CLOCK_IN_ONLY" ? `${hours(cell.segments?.[0]?.start ?? 0)}-` : null;

/** A day cell drawn from what the grid sends; a work day of approved annual leave shows the leave badge. */
export function consoleCellContent(cell: Cell) {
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
      : cameIn(cell) ?? plannedStart(cell);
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
    default:
      return cameIn(cell) ?? plannedStart(cell);
  }
}

/** A cell whose text has more than four characters ("10:30", "+2:30"), or more than three on a badge ("8h+2", "9:30"). */
export const isWideCell = (cell: Cell) => {
  const { declared, entry_kind, recognised, unrecognised } = cell;
  return entry_kind === "DECLARED" && declared ? declaredText(declared).length > 3 : (plannedText(cell)?.length ?? 0) > 3 || [recognised - 480, unrecognised].some((extra) => extra > 0 && extra % 60 > 0);
};

/** The day columns. */
export const dayColumns = (days: readonly string[], rows: readonly GridRow[]): DayColumn[] => days.map((d) => {
  const tone = columnTone(rows.flatMap((r) => cellOn(r, d)?.plan_kind ?? []));
  return { key: d, label: Number(d.slice(8)), sub: tone === "holiday" ? t("attendanceRecords.grid.holidayShort") : weekdayText(d), tone };
});

/** A day still without a record says when its shift starts, by the name its rotation gives it where it has one: "D", "09", "9:30". */
const plannedText = ({ entry_kind, off_work, shift, slot_code }: Cell) => entry_kind || off_work || !shift ? null : slot_code ?? startText(shift.start);
const plannedStart = (cell: Cell) => {
  const text = plannedText(cell);
  return text && <GridCellBadge tone="plan">{text}</GridCellBadge>;
};
