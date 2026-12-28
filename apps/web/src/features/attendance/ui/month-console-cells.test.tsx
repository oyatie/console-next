// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { GridCellBadge } from "../../../ui/person-day-grid/person-day-grid";
import type { GridRow } from "../api";
import { consoleCellContent } from "./month-console-cells";

beforeAll(() => loadCatalog("ko"));

const cell = (over: Partial<GridRow["cells"][number]>): GridRow["cells"][number] =>
  ({ date: "2026-10-13", plan_kind: "WORK", recognised: 0, unrecognised: 0, not_worked: 0, ...over });

test("a work day of approved annual leave shows the leave badge the month board draws", () => {
  const html = renderToStaticMarkup(<>{consoleCellContent(cell({ off_work: "ANNUAL_LEAVE" }))}</>);
  expect(html).toContain('data-badge="annual"');
  expect(html).toContain(`>${t("attendanceRecords.cell.ANNUAL_LEAVE")}<`);
});

test("a day with a half of approved leave names the half until a record says more", () => {
  const half = cell({ half_leave: ["PM"] });
  expect(renderToStaticMarkup(<>{consoleCellContent(half)}</>)).toBe(renderToStaticMarkup(<GridCellBadge tone="half">{t("leave.type.halfMark")}</GridCellBadge>));
  expect(renderToStaticMarkup(<>{consoleCellContent({ ...half, entry_kind: "TIMES", recognised: 240 })}</>)).toContain('data-badge="half"');
  expect(renderToStaticMarkup(<>{consoleCellContent({ ...half, entry_kind: "TIMES", recognised: 240, marks: ["LATE"] })}</>)).toContain('data-badge="late"');
});

test("a day of a leave of absence stays blank, as the board draws no mark for it", () => {
  expect(consoleCellContent(cell({ off_work: "LEAVE_OF_ABSENCE" }))).toBeNull();
});

type Cell = GridRow["cells"][number];
const html = (cell: Cell) => renderToStaticMarkup(<>{consoleCellContent(cell)}</>);
const declared = (work: number, overtime: number, marks: Cell["marks"], plan_kind: Cell["plan_kind"] = "WORK"): Cell =>
  ({ date: "2026-10-06", plan_kind, entry_kind: "DECLARED", declared: { plain: work, overtime }, recognised: work + overtime, unrecognised: 0, not_worked: 0, marks });

test("a day recorded as hours shows them as typed, and a missing schedule does not block it", () => {
  expect(html(declared(480, 0, []))).toBe("8h");
  expect(html(declared(480, 120, []))).toContain(">8h+2<");
  expect(html(declared(480, 120, ["UNAPPROVED_EXCESS"]))).toContain(">8h+2<");
  const unscheduled = html(declared(600, 0, ["NO_SCHEDULE", "UNAPPROVED_EXCESS"], "NO_SCHEDULE"));
  expect(unscheduled).toContain(">10h<");
  expect(unscheduled).not.toContain("blocking");
  expect(html({ ...declared(0, 0, ["NO_SCHEDULE"], "NO_SCHEDULE"), entry_kind: undefined, declared: undefined })).toContain("blocking");
});

test("somebody at work shows when they came in, and is marked once the clock-out is missed", () => {
  const came: Partial<Cell> = { entry_kind: "CLOCK_IN_ONLY", segments: [{ start: 480, end: 481 }] };
  for (const plan_kind of ["WORK", "REST_DAY", "PUBLIC_HOLIDAY"] as const) expect(renderToStaticMarkup(<>{consoleCellContent(cell({ ...came, plan_kind }))}</>)).toBe("8-");
  expect(renderToStaticMarkup(<>{consoleCellContent(cell({ ...came, marks: ["MISSING_OUT"] }))}</>)).toContain('data-badge="blocking"');
});
