// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect as browserExpect, type Route } from "@playwright/test";
import { test } from "vitest";
import { t } from "@console/i18n";
import { serveMonthTab } from "./month-tab.browser-harness";

const tab = serveMonthTab(".cache/vite-month-save-focus-test");

// Saving is asked for from the grid, by key: its first question takes the next key, and leaving it gives the grid back.
test("the save opened from the grid takes the cursor, and Escape gives it back to the grid", async () => {
  const page = tab.page();
  await page.clock.setFixedTime(new Date("2026-12-01T09:00:00+09:00"));
  await tab.open("today", 1440);
  await page.route("**/api/v1/attendance/entries/preview", async (route: Route) => {
    const { cells } = route.request().postDataJSON() as { cells: { employee_id: string; work_date: string }[] };
    const none = { blocking: 0, decision: 0, info: 0 };
    await route.fulfill({ json: { cells: cells.map((c) => ({ employee_id: c.employee_id, work_date: c.work_date, status: "OK" })), ok: cells.length, unchanged: 0, refused: 0, conflicts: 0, closes: none, opens: none } });
  });
  const grid = page.getByRole("grid", { name: t("attendanceRecords.grid.label"), exact: true });
  await grid.getByRole("gridcell", { name: /^Kim 2026-12-01/ }).click();
  await page.keyboard.type("9-18");
  await page.keyboard.press("Enter");
  await grid.focus();
  await page.keyboard.press("ControlOrMeta+s");
  const pane = page.locator("[data-pane]").filter({ hasText: t("attendanceRecords.save.title", { count: 1 }) });
  await browserExpect(pane).toBeVisible();
  await browserExpect(pane.locator("input:enabled").first()).toBeFocused();
  await page.keyboard.press("Escape");
  await browserExpect(pane).toHaveCount(0);
  await browserExpect(grid).toBeFocused();
});
