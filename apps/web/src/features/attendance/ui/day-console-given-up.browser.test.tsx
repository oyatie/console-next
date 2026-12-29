// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, test } from "vitest";
import { expect as element } from "@playwright/test";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { openBrowserTestPage, type Page } from "../../../lib/browser-test";
import { closedText } from "../present";
import { board, entry, marks, serveDayBoard } from "./day-console-view.browser-harness";

const served = serveDayBoard(".cache/vite-day-console-given-up-test");
let page: Page;
beforeAll(() => { page = served.page(); });

// Read again after the refusal, the row takes no value any more: its typed day must not hold up the colleague's.
test.each([
  { met: "a colleague who can record it", code: "own_row", now: { own: true }, why: () => t("attendanceRecords.grid.ownRow") },
  { met: "a closed month", code: "entry_month_closed", now: { month_state: { state: "CLOSED" as const } }, why: () => closedText("2026-11-16") },
])("a typed day that meets $met is given up in words, and the colleague's day is saved", async ({ code, now, why }) => {
  const [office] = board.groups, [kim] = office!.rows, choi = { ...kim!, employee_id: "00000000-0000-4000-8000-000000000003", employee_number: "E-3", name: "Choi" };
  let refused = false;
  const asked: string[][] = [];
  await page.route("**/api/v1/attendance/days?*", route => route.fulfill({ json: { ...board, groups: [{ ...office, people: 2, rows: [refused ? { ...kim, ...now } : { ...kim, own_alone: code === "own_row" }, choi] }] } }));
  await page.route("**/api/v1/attendance/entries/preview", route => {
    const { cells } = route.request().postDataJSON() as { cells: components["schemas"]["AttendanceCellInput"][] };
    asked.push(cells.map(c => c.employee_id));
    const answers = cells.map(({ employee_id, work_date }) => employee_id === kim!.employee_id
      ? { employee_id, work_date, status: "REFUSED", code, approves_minutes: 0 } : { employee_id, work_date, status: "OK", approves_minutes: 0 });
    refused ||= answers.some(c => c.status === "REFUSED");
    return route.fulfill({ json: { cells: answers, ok: 1, unchanged: 0, refused: answers.length - 1, opens: marks, closes: marks } });
  });
  const field = (name: string) => page.getByRole("textbox", { name: t("attendanceRecords.board.record", { name }), exact: true });
  await openBrowserTestPage(page, `${served.url()}?platform=Win32`, field("Kim"));
  await field("Kim").fill("9-18");
  await field("Choi").fill("9-17");
  await page.keyboard.press("Control+s");
  const pane = page.getByRole("complementary", { name: t("attendanceRecords.save.title", { count: 1 }), exact: true });
  await element(pane).toBeVisible();
  await element(page.getByRole("status").filter({ hasText: `Kim 9-18 · ${why()}` })).toBeVisible();
  await element(field("Kim")).toHaveCount(0);
  await element(field("Choi")).toHaveValue("9-17");
  await element(pane.getByText(t("attendanceRecords.save.left", { count: 1 }))).toHaveCount(0);
  await element.poll(() => asked.at(-1)).toEqual([choi.employee_id]);
  await page.route("**/api/v1/attendance/entries", route => route.fulfill({ status: 201, json: { batch_id: entry.batch_id, saved: 1, unchanged: 0, opens: { ...marks, blocking: 0 }, closes: marks } }));
  await pane.getByRole("radio", { name: t("attendanceRecords.evidence.PAPER_SHEET"), exact: true }).locator("xpath=ancestor::label[1]").click();
  await pane.getByRole("button", { name: t("attendanceRecords.save.commit", { count: 1 }), exact: true }).click();
  await element(page.getByRole("status").filter({ hasText: t("attendanceRecords.receipt.saved", { saved: 1, opens: 0 }) })).toContainText(`Kim 9-18 · ${why()}`);
}, 60_000);

// Nothing is left to save then, so the pane goes and the line behind it says why.
test("the only typed day given up closes the save pane over the line that says so", async () => {
  const [office] = board.groups, [kim] = office!.rows;
  let refused = false;
  await page.route("**/api/v1/attendance/days?*", route => route.fulfill({ json: { ...board, groups: [{ ...office, rows: [{ ...kim, own: refused }] }] } }));
  await page.route("**/api/v1/attendance/entries/preview", route => {
    refused = true;
    return route.fulfill({ json: { cells: [{ employee_id: kim!.employee_id, work_date: "2026-11-16", status: "REFUSED", code: "own_row", approves_minutes: 0 }], ok: 0, unchanged: 0, refused: 1, opens: marks, closes: marks } });
  });
  const field = page.getByRole("textbox", { name: t("attendanceRecords.board.record", { name: "Kim" }), exact: true });
  await openBrowserTestPage(page, `${served.url()}?platform=Win32`, field);
  await field.fill("9-18");
  await page.keyboard.press("Control+s");
  await element(page.getByRole("status").filter({ hasText: `Kim 9-18 · ${t("attendanceRecords.grid.ownRow")}` })).toBeVisible();
  await element(page.locator("[data-pane]")).toHaveCount(0);
}, 60_000);
