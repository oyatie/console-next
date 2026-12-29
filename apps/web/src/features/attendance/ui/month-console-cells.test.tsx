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

test("a day clocked after the close keeps what it shows and gets a marked corner only while pay may change", () => {
  const recorded = { entry_kind: "TIMES", recognised: 420 } as const;
  const shown = (owed: boolean) => renderToStaticMarkup(<>{consoleCellContent(cell({ ...recorded, clock_difference: { owed, clocked_at: "2026-10-13T12:00:00Z" } }))}</>);
  expect(shown(true)).toMatch(/^7<span[^>]*data-corner/);
  expect(shown(false)).toBe("7");
});

test("a day without a record says when its shift starts, or what the rotation calls it", () => {
  const plan = (over: Partial<GridRow["cells"][number]>) => renderToStaticMarkup(<>{consoleCellContent(cell({ shift: { start: 540, end: 1080 }, ...over }))}</>);
  expect(plan({})).toContain(">09<");
  expect(plan({ shift: { start: 570, end: 1080 } })).toContain(">9:30<");
  expect(plan({ shift: { start: 1320, end: 1860 }, slot_code: "N" })).toContain(">N<");
  expect(plan({ plan_kind: "PUBLIC_HOLIDAY" })).toContain(">09<");
  // What happened or is missing on the day comes first.
  for (const over of [{ entry_kind: "TIMES", recognised: 480 }, { entry_kind: "ABSENT" }, { marks: ["NO_RECORD"] }, { off_work: "ANNUAL_LEAVE" }, { off_work: "LEAVE_OF_ABSENCE" }, { half_leave: ["AM"] }] as const) expect(plan(over as Partial<GridRow["cells"][number]>)).not.toContain('data-badge="plan"');
});

test("whoever is still at work shows when they came, and only an owed clock-out is an issue", () => {
  const came = cell({ entry_kind: "CLOCK_IN_ONLY", segments: [{ start: 417, end: 417 }], shift: { start: 420, end: 900 } });
  expect(consoleCellContent(came)).toBe("6:57-");
  expect(renderToStaticMarkup(<>{consoleCellContent({ ...came, marks: ["MISSING_OUT"] })}</>)).toContain("blocking");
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

test("a day with clock times and no record says so on the sheet, in the tone of what it waits for", () => {
  const words = t("attendance.monthConsole.grid.badge.clocked");
  const drawn = (over: Partial<Cell>) => html(cell({ clocked: true, ...over }));
  const badge = (tone: "blocking" | "unapproved") => renderToStaticMarkup(<GridCellBadge tone={tone}>{words}</GridCellBadge>);
  expect(drawn({ marks: ["NO_RECORD"] })).toBe(badge("blocking"));
  expect(drawn({ marks: ["NO_RECORD"], half_leave: ["AM"] })).toBe(badge("blocking"));
  expect(drawn({ plan_kind: "WEEKLY_HOLIDAY" })).toBe(badge("unapproved"));
  // Still at work, or clocked as scheduled after the close: nobody has to do anything.
  expect(drawn({ date: "2999-12-31" })).toBe(words);
  expect(drawn({ clock_difference: { owed: false, clocked_at: "2026-10-13T12:00:00Z" } })).toBe(words);
  // Without a schedule that comes first.
  expect(drawn({ plan_kind: "NO_SCHEDULE", marks: ["NO_SCHEDULE"] })).not.toContain(words);
});

test("somebody at work shows when they came in, and is marked once the clock-out is missed", () => {
  const came: Partial<Cell> = { entry_kind: "CLOCK_IN_ONLY", segments: [{ start: 480, end: 481 }] };
  for (const plan_kind of ["WORK", "REST_DAY", "PUBLIC_HOLIDAY"] as const) expect(renderToStaticMarkup(<>{consoleCellContent(cell({ ...came, plan_kind }))}</>)).toBe("8-");
  expect(renderToStaticMarkup(<>{consoleCellContent(cell({ ...came, marks: ["MISSING_OUT"] }))}</>)).toContain('data-badge="blocking"');
});
