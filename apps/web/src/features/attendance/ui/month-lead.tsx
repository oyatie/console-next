// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import type { GridRow } from "../api";
import { shortOfSchedule } from "../domain/grid";

/** The month table's columns before the days: whose row it is and, while somebody lacks one, the way to a schedule. */
export function monthLead(rows: readonly GridRow[], consoleOrder: boolean | undefined, onAssign?: (row: GridRow) => void) {
  const codeLead = { key: "no", header: t("attendanceRecords.grid.number"), cell: (r: GridRow) => r.employee_number ?? "", width: "code" as const };
  const nameLead = { key: "name", header: t("attendanceRecords.grid.name"), width: "name" as const, cell: (r: GridRow) => (
    <>
      <Link from="/attendance" to="." search={(s) => ({ ...s, person: r.employee_id })}>{r.name}</Link>
      {r.own && <bdi className="muted"> {t("attendanceRecords.grid.ownTag")}</bdi>}
    </>
  ) };
  const hasUnscheduled = rows.some((r) => r.cells.some((c) => shortOfSchedule(c.marks)));
  const hasPosition = rows.some((r) => Boolean(r.position));
  const hasUnit = rows.some((r) => Boolean(r.unit_name));
  const scheduleLead = {
    key: "schedule", header: t("attendanceRecords.day.plan"), width: "name" as const,
    cell: (r: GridRow) => r.cells.some((c) => shortOfSchedule(c.marks)) ? <>
      {t("attendance.dayKind.NO_SCHEDULE")} {onAssign && <Button size="sm" onPointerDown={(e) => e.stopPropagation()} onClick={() => onAssign(r)}>{t("attendanceRecords.unscheduled.assign")}</Button>}
    </> : null,
  };
  const positionLead = { key: "position", header: t("attendance.monthConsole.grid.position"), width: "name" as const, hideOnPhone: true, cell: (r: GridRow) => r.position ?? "–" };
  const unitLead = { key: "unit", header: t("attendance.monthConsole.grid.unit"), width: "name" as const, hideOnPhone: true, cell: (r: GridRow) => r.unit_name ?? "–" };
  return consoleOrder
    ? [nameLead, codeLead, ...(hasUnscheduled ? [scheduleLead] : hasPosition ? [positionLead] : hasUnit ? [unitLead] : [])]
    : [codeLead, nameLead, ...(hasUnscheduled ? [scheduleLead] : [])];
}
