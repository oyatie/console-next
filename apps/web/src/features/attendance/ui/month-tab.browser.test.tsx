// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as browserExpect, type Page, type Route } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { createServer, type ViteDevServer } from "vite";
import type { components } from "@console/api/schema";
import { browserEngine, browserTestOptimizeDeps, type Browser } from "../../../lib/browser-test";

const [fixtureUrl] = Object.values(import.meta.glob<string>("./month-tab.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));

type Month = components["schemas"]["AttendanceMonthGrid"];
const DAYS = Array.from({ length: 31 }, (_, i) => `2026-12-${String(i + 1).padStart(2, "0")}`);
const weekday = (date: string) => ![0, 6].includes(new Date(`${date}T00:00:00Z`).getUTCDay());
const person = (n: number, name: string, number: string, scheduled: boolean): Month["rows"][number] => ({
  employee_id: `00000000-0000-4000-8000-00000000000${n}`, employee_number: number, name, own: false, month_state: { state: "OPEN" },
  cells: DAYS.map((date) => scheduled
    ? { date, plan_kind: weekday(date) ? "WORK" : "WEEKLY_HOLIDAY", recognised: 0, unrecognised: 0, not_worked: 0 }
    : { date, plan_kind: "NO_SCHEDULE", recognised: 0, unrecognised: 0, not_worked: 0, marks: ["NO_SCHEDULE"] }),
  totals: { recognised: 0, approved: 0, unrecognised: 0, not_worked: 0, blocking: scheduled ? 0 : DAYS.length, decision: 0 },
});
// The month read before Kim's schedule was assigned, and after. Kim was hired on the 1st and sorts first by number, so
// their exceptions lead the list only in the old read.
const month = (assigned: boolean): Month => ({
  month: "2026-12", people_total: 2, work_pattern_summary: assigned ? "Office 09-18" : null,
  rows: [person(1, "Kim", "E-000001", assigned), person(2, "Lee", "GN-0101", false)],
});

let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({
    configFile: false, cacheDir: ".cache/vite-month-tab-test", logLevel: "error",
    define: { "process.env.VIRT_ON": "true" },
    optimizeDeps: { ...browserTestOptimizeDeps, entries: ["apps/web/src/features/attendance/ui/month-tab.browser-fixture.tsx"] },
    resolve: { dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), dirname(realpathSync("node_modules/pretendard"))] } },
  });
  await server.listen();
  browser = await browserEngine().launch();
  page = await browser.newPage({ viewport: { width: 1280, height: 720 } });
}, 60_000);
afterAll(async () => {
  await browser?.close();
  await server?.close();
});

/** The tab over a held server: its first month read answers the old month; every later one waits for `answer`. */
async function open(search: string) {
  await page.unrouteAll({ behavior: "ignoreErrors" });
  const reads: Route[] = [];
  let answer!: () => void;
  const answered = new Promise<void>((resolve) => (answer = resolve));
  await page.route("**/api/v1/**", (route) => route.fulfill({ status: 404, json: { code: "not_found" } }));
  await page.route("**/api/v1/attendance/month?*", async (route) => {
    reads.push(route);
    if (reads.length > 1) await answered;
    await route.fulfill({ json: month(reads.length > 1) });
  });
  await page.route("**/month-tab-test*", (route) => route.fulfill({
    contentType: "text/html",
    body: `<html lang="ko"><div id="root"></div><script type="module" src="${fixtureUrl}"></script></html>`,
  }));
  await page.goto(`${server.resolvedUrls!.local[0]}month-tab-test?${search}`);
  return { reads, answer };
}

const grid = () => page.getByRole("grid", { name: t("attendanceRecords.grid.label"), exact: true });
const issues = () => page.getByRole("grid", { name: t("attendance.monthConsole.bottom.issuesTitle"), exact: true });

test.each(["console", "baseline"])("in %s, a month a command changed is drawn from its re-read, never from the old read", async (look) => {
  const { reads, answer } = await open(`arrival=changed&look=${look}`);
  // The page is up (Console's head, Classic's toolbar, as on a first visit) and has asked for the month again.
  await browserExpect(look === "console" ? page.getByRole("heading", { level: 1, name: t("attendance.title") }) : page.getByRole("toolbar", { name: t("attendanceRecords.toolbar.label") })).toBeVisible();
  await browserExpect.poll(() => reads.length).toBe(2);
  // The old read (Kim unscheduled, their exceptions first in the list) would be drawn now and swapped when the
  // re-read lands, moving the rows under whatever the person is pressing.
  await browserExpect(grid()).toHaveCount(0);
  answer();
  await browserExpect(grid()).toBeVisible();
  await browserExpect(grid().getByRole("gridcell", { name: /^Kim 2026-12-01/ })).not.toHaveAccessibleName(new RegExp(t("attendanceRecords.mark.NO_SCHEDULE")));
  if (look === "console") await browserExpect(issues().getByRole("row").nth(1)).toContainText("Lee");
  expect(reads).toHaveLength(2);
});

test("a month no command changed draws at once, and keeps its rows while a later change re-reads", async () => {
  const { reads, answer } = await open("arrival=clean");
  await browserExpect(issues().getByRole("row").nth(1)).toContainText("Kim");
  expect(reads).toHaveLength(1);
  await page.evaluate(() => void (window as unknown as { changeMonth: () => unknown }).changeMonth());
  await browserExpect.poll(() => reads.length).toBe(2);
  await browserExpect(issues().getByRole("row").nth(1)).toContainText("Kim");
  answer();
  await browserExpect(issues().getByRole("row").nth(1)).toContainText("Lee");
});
