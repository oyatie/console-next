// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect } from "@playwright/test";
import type { components } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import entryWords from "../../backend/crates/attendance/domain/data/entry-words.json" with { type: "json" };
import headers from "../../packages/i18n/src/catalogs/import-restricted-headers.json" with { type: "json" };
import { pasteText } from "../helpers/attendance-records";
import { test } from "../locale-fixture";
import { attendanceBoardScreens } from "../states/attendance";
import { saeonAttendanceMonthGrid, saeonAttendanceScheduleTree } from "./attendance-saeon";
import { screenAccess } from "./fixtures";
import { mockRoute } from "./route";
import { saeonAdminToken, saeonAdminUser } from "./saeon";
import { enableConsole } from "./saeon-mod5-6";
import { mockScreen } from "./screen";

type S = components["schemas"];

test.beforeAll(() => loadCatalog("ko"));

const { attendanceRowTitles: titles, employeeNameTitles, employeeNumberTitles } = headers;
const [WORK_DAY, NEXT_DAY, REST_DAY] = ["2026-10-06", "2026-10-07", "2026-10-17"];
const none = { blocking: 0, decision: 0, info: 0 };

test("a sheet with rows of basic, overtime and night hours goes into the month, and what it leaves open is named", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await enableConsole(page, "light");
  await mockScreen(page, attendanceBoardScreens[0]!, "populated");
  const grid = saeonAttendanceMonthGrid();
  for (const row of grid.rows) row.cells = row.cells.map((c) => ([WORK_DAY, NEXT_DAY, REST_DAY].includes(c.date) ? { date: c.date, plan_kind: c.plan_kind, recognised: 0, unrecognised: 0, not_worked: 0, marks: [] } : c));
  await mockRoute(page, "post", "/api/v1/auth/token/refresh", { status: 200, json: saeonAdminToken() });
  await mockRoute(page, "get", "/api/v1/users/me", { status: 200, json: saeonAdminUser() });
  await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: screenAccess("/attendance") });
  await mockRoute(page, "get", "/api/v1/release-toggles", { status: 200, json: { enabled: ["attendance-declared-hours"] } });
  await mockRoute(page, "get", "/api/v1/attendance/schedule/tree", { status: 200, json: saeonAttendanceScheduleTree() });
  await mockRoute(page, "get", "/api/v1/attendance/month", { status: 200, json: grid });
  const asked: { value: string; work_date: string }[][] = [];
  await mockRoute(page, "post", "/api/v1/attendance/entries/preview", (req) => {
    const { cells } = req.postDataJSON() as { cells: { employee_id: string; work_date: string; value: string }[] };
    asked.push(cells);
    const json: S["AttendanceSavePreview"] = { cells: cells.map(({ employee_id, work_date }) => ({ employee_id, work_date, status: "OK" })), ok: cells.length, unchanged: 0, refused: 0, conflicts: 0, closes: none, opens: none };
    return { status: 200, json };
  });
  await page.goto("/attendance?month=2026-10");
  const [one, two] = grid.rows.filter((r) => !r.own && r.cells.some((c) => c.date === WORK_DAY));
  const table = page.getByRole("grid", { name: t("attendanceRecords.grid.label"), exact: true });
  const cell = (name: string, date: string) => table.getByRole("gridcell", { name: new RegExp(`^${name} ${date}`) });
  await cell(one!.name, WORK_DAY).click();
  await table.focus();
  const [basic, over, night, holiday, total] = [titles.basic[0]!, titles.overtime[0]!, titles.night[0]!, titles.holiday[0]!, titles.total[0]!];
  await pasteText(page, [
    [employeeNumberTitles[0], employeeNameTitles[0], "rowtype", "6", "7", "17", total],
    [one!.employee_number, one!.name, basic, "8", "8", "", "16"],
    ["", "", over, "2", "", "4", "6"],
    ["", "", night, "3", "", "", "3"],
    ["", "", holiday, "", "", "", ""],
    [two!.employee_number, two!.name, basic, "8", "8", "", "16"],
    ["", "", holiday, "", "8", "", "8"],
    ["99999", "Park", basic, "8", "8", "", "16"],
  ].map((row) => row.join("\t")).join("\n"));

  const preview = page.getByRole("dialog", { name: t("attendanceRecords.paste.preview.title") });
  const open = preview.getByRole("table", { name: t("attendanceRecords.paste.preview.left") });
  await expect(open.getByRole("row", { name: new RegExp(`${two!.name}.*10-07 ${basic}: 8 · ${holiday}: 8.*${t("attendanceRecords.paste.left.rowsClash")}`) })).toBeVisible();
  await expect(preview.getByText("99999 Park")).toBeVisible();
  await expect(preview.getByText(total, { exact: true })).toBeVisible();
  await preview.getByRole("button", { name: t("attendanceRecords.paste.preview.accept", { cells: 4 }) }).click();

  const nightWord = entryWords.words.night[0]!;
  await expect(cell(one!.name, WORK_DAY)).toHaveAccessibleName(new RegExp(t("attendanceRecords.grid.draftOf", { value: `8h\\+2h ${nightWord} 3h` })));
  await expect(cell(one!.name, REST_DAY)).toHaveAccessibleName(new RegExp(t("attendanceRecords.grid.draftOf", { value: "0h\\+4h" })));
  // The day the sheet leaves open stays as a refused draft that the save names; the others are asked for.
  await page.keyboard.press("ControlOrMeta+s");
  await expect(page.getByRole("list", { name: t("attendanceRecords.save.left", { count: 1 }) }).getByText(new RegExp(`${two!.name}.*${basic}: 8 · ${holiday}: 8`))).toBeVisible();
  await expect.poll(() => asked.at(-1)?.map((c) => `${c.work_date} ${c.value}`).sort()).toEqual([`${WORK_DAY} 8h`, `${WORK_DAY} 8h+2h ${nightWord} 3h`, `${NEXT_DAY} 8h`, `${REST_DAY} 0h+4h`]);
});
