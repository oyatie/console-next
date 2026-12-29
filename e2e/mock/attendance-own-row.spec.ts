// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, type Page } from "@playwright/test";
import type { components } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { expectAxe, fits } from "../a11y";
import { shot } from "../shots";
import { attendanceBoardScreens } from "../states/attendance";
import { attendanceDayBoard } from "./attendance-board";
import { id } from "./fixtures";
import { mockRoute } from "./route";
import { mockScreen } from "./screen";

type S = components["schemas"];
const [monthScreen, dayScreen] = attendanceBoardScreens;
const NAME = attendanceDayBoard.groups[0]!.rows[1]!.name;
const mine = { alone: { own: false, own_alone: true }, shared: { own: true } } as const;

test.beforeAll(() => loadCatalog("ko"));

/** The second person of the board is the reader; a write of theirs is kept for the test to look at. */
async function setup(page: Page, who: keyof typeof mine) {
  const fixture = await mockScreen(page, monthScreen, "populated");
  const cells = Array.from({ length: 31 }, (_, i) => ({ date: `2026-10-${String(i + 1).padStart(2, "0")}`, plan_kind: "WORK", recognised: 0, unrecognised: 0, not_worked: 0, marks: ["NO_RECORD"] }) as const);
  const rows = attendanceDayBoard.groups[0]!.rows.map((row, i) => ({ ...row, ...(i ? mine[who] : {}) }));
  const totals = { recognised: 0, approved: 0, unrecognised: 0, not_worked: 0, blocking: 31, decision: 0 };
  const grid: S["AttendanceMonthGrid"] = { month: "2026-10", people_total: 2, rows: rows.map(row => ({ ...row, totals, cells: cells.map(c => ({ ...c, marks: [...c.marks] })) })) };
  await mockRoute(page, "get", "/api/v1/attendance/month", { status: 200, json: grid });
  await mockRoute(page, "get", "/api/v1/attendance/days", { status: 200, json: { ...attendanceDayBoard, groups: [{ ...attendanceDayBoard.groups[0]!, rows }] } });
  const saved: S["AttendanceSaveInput"][] = [];
  await mockRoute(page, "post", "/api/v1/attendance/entries", request => {
    saved.push(request.postDataJSON());
    return { status: 201, json: { batch_id: id(702), saved: 1, unchanged: 0, closes: { blocking: 1, decision: 0, info: 0 }, opens: { blocking: 0, decision: 0, info: 0 } } };
  });
  return { fixture, saved };
}

const cellOf = (page: Page) => page.getByRole("grid", { name: t("attendanceRecords.grid.label"), exact: true }).getByRole("gridcell", { name: new RegExp(`^${NAME} 2026-10-06`) });

test("who records alone types their own day into the month, told why and that it is marked", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const { fixture, saved } = await setup(page, "alone");
  await page.goto(monthScreen.path);
  await cellOf(page).dblclick();
  await expect(page.getByText(t("attendanceRecords.grid.ownAlone"), { exact: true })).toBeVisible();
  await page.keyboard.type("9-18");
  await page.keyboard.press("Enter");
  await page.keyboard.press("ControlOrMeta+s");
  const pane = page.locator('aside[data-pane="record"]');
  await pane.getByRole("radio", { name: t("attendanceRecords.evidence.PAPER_SHEET"), exact: true }).locator("xpath=ancestor::label[1]").click();
  await expectAxe(page, "own row alone");
  await fits(page, "own row alone");
  await shot(page, "own-row-alone-month-1440");
  await pane.getByRole("button", { name: t("attendanceRecords.save.commit", { count: 1 }), exact: true }).click();
  await expect.poll(() => saved.map(s => s.cells)).toEqual([[{ employee_id: id(101), work_date: "2026-10-06", value: "9-18" }]]);
  expect(fixture.unexpected).toEqual([]);
});

test("beside somebody who can record it, the own day opens to read and says who does", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const { fixture, saved } = await setup(page, "shared");
  await page.goto(monthScreen.path);
  await cellOf(page).dblclick();
  await page.keyboard.type("9-18");
  await page.keyboard.press("Enter");
  await expect(page.getByText(t("attendanceRecords.grid.ownRow"), { exact: true }).first()).toBeVisible();
  await expect(page.getByText(t("attendanceRecords.grid.ownAlone"), { exact: true })).toHaveCount(0);
  await shot(page, "own-row-shared-month-1440");
  expect(saved).toEqual([]);
  expect(fixture.unexpected).toEqual([]);
});

for (const detail of [false, true]) for (const width of [1440, 390]) test(`the day${detail ? "'s detail" : ""} says at ${width}px that the own day is recorded alone and marked`, async ({ page }) => {
  await page.setViewportSize({ width, height: 900 });
  const { fixture } = await setup(page, "alone");
  await page.goto(`${dayScreen.path}${detail ? "&detail=true" : ""}`);
  await expect(page.getByText(t("attendanceRecords.grid.ownAlone"))).toHaveCount(1);
  await expect(page.getByRole("textbox", { name: t(detail ? "attendanceRecords.detail.inputFor" : "attendanceRecords.board.record", { name: NAME }) })).toBeEditable();
  await expectAxe(page, `own day alone ${detail} ${width}`);
  await fits(page, `own day alone ${detail} ${width}`);
  await shot(page, `own-row-alone-day${detail ? "-detail" : ""}-${width}`);
  expect(fixture.unexpected).toEqual([]);
});
