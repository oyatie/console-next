// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { expect as browserExpect } from "@playwright/test";
import { t } from "@console/i18n";
import { dayPaneHead } from "../present";
import { person, serveMonthTab } from "./month-tab.browser-harness";

const tab = serveMonthTab(".cache/vite-month-tab-moved-test");

// Moved out of a closed workplace in mid-month: the grid closes the whole row, so typing there is no way to record a day since.
// In an open row it is typed in the grid, so the pane makes way for it.
test.each(["CLOSED", "OPEN"] as const)("a day still open is recorded in its own pane after a move, in the grid where the row is open (%s)", async (state) => {
  const page = tab.page(), date = "2026-12-17";
  const whole = person("2026-12", 2, "Lee", "GN-0101", true);
  const lee = { ...whole, month_state: { state }, cells: whole.cells.map((c) => (c.date === date ? { ...c, marks: ["NO_RECORD" as const] } : c)) };
  const { readsOf } = await tab.open("arrival=clean", 1280, undefined, (month) => ({ month, people_total: 1, work_pattern_summary: "Office 09-18", rows: [lee] }));
  await page.route("**/api/v1/attendance/people/*/month?*", (route) => route.fulfill({ json: {
    name: "Lee", history: [], month_state: { state },
    days: [{ date, plan: { kind: "WORK" }, marks: ["NO_RECORD"], recognition: { recorded: 0, recognised: 0, regular: 0, approved: 0, early_unrecognised: 0, late_unrecognised: 0, late_in: 0, early_out: 0, away: 0, approval_unused: 0 }, month_state: { state: "OPEN" } }],
  } }));
  await page.getByRole("grid", { name: t("attendance.monthConsole.bottom.issuesTitle"), exact: true }).getByRole("row").nth(1).click();
  await page.getByRole("button", { name: t("attendanceRecords.day.rewrite"), exact: true }).click();
  const pane = (mode: "view" | "record") => page.getByRole("heading", { name: dayPaneHead(mode, date, lee).title });
  await browserExpect(pane("view")).toHaveCount(0);
  await browserExpect(pane("record")).toHaveCount(state === "CLOSED" ? 1 : 0);
  expect(readsOf("2026-12")).toBe(1);
});
