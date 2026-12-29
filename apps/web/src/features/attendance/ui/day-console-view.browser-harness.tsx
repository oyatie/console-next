// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { afterAll, beforeAll } from "vitest";
import { createServer, type ViteDevServer } from "vite";
import type { components } from "@console/api/schema";
import { loadCatalog } from "@console/i18n";
import { browserEngine, browserTestOptimizeDeps, type Browser, type Page, platformFromAddress } from "../../../lib/browser-test";

const [fixture] = Object.values(import.meta.glob<string>("./day-console-view.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
export const marks = { blocking: 1, decision: 0, info: 0 };
export const plan: components["schemas"]["AttendancePlan"] = { kind: "WORK", holiday_work: false, shift: { start: 540, end: 1080, breaks: [] } };
export const recognition = { recorded: 0, recognised: 0, regular: 0, approved: 0, early_unrecognised: 0, late_unrecognised: 0, late_in: 0, early_out: 0, away: 0, approval_unused: 0 };
const LEE = "00000000-0000-4000-8000-000000000002";
export const entry: components["schemas"]["AttendanceEntry"] = {
  id: "00000000-0000-4000-8000-0000000000e1", batch_id: "00000000-0000-4000-8000-0000000000b1", kind: "TIMES", segments: [{ start: 540, end: 1080 }],
  source: "MANUAL", evidence_kind: "PAPER_SHEET", undone: false, created_at: "2026-11-16T09:00:00Z", created_by_name: "Park",
};
const lee = { date: "2026-11-16", plan, marks: [], recognition, entry };
// Kim has no record for the day, typed in place on the board; Lee's recorded day is opened and corrected in the pane.
export const board: components["schemas"]["AttendanceDayBoard"] = {
  date: "2026-11-16", judged: true, marks,
  ledger: { people: 2, no_schedule: 0, rest: 0, normal: 1, no_record: 1, pending: 0, missing_out: 0, absent: 0, outside: 0, trip: 0, late_or_early: 0 },
  groups: [{ workplace_id: "00000000-0000-4000-8000-0000000000a1", name: "Head office", people: 2, normal: 1, no_schedule: 0, marks, hidden: 0, rows: [{
    employee_id: "00000000-0000-4000-8000-000000000001", employee_number: "E-1", name: "Kim", own: false, month_state: { state: "OPEN" },
    day: { date: "2026-11-16", plan, marks: ["NO_RECORD"], recognition },
  }, { employee_id: LEE, employee_number: "E-2", name: "Lee", own: false, month_state: { state: "OPEN" }, day: lee }] }],
};
const leeMonth: components["schemas"]["AttendancePersonMonth"] = {
  employee_id: LEE, employee_number: "E-2", name: "Lee", month: "2026-11", days: [lee], history: [], provisional: false, month_state: { state: "OPEN" },
  totals: { recognised: 0, approved: 0, unrecognised: 0, not_worked: 0, blocking: 0, decision: 0 },
};

/** Serves the day board to a browser for the tests of one file. `cache` is the file's own. */
export function serveDayBoard(cache: string) {
  let server: ViteDevServer;
  let browser: Browser;
  let page: Page;
  beforeAll(async () => {
    await loadCatalog("ko");
    server = await createServer({ configFile: false, cacheDir: cache, logLevel: "error",
      optimizeDeps: browserTestOptimizeDeps,
      resolve: { dedupe: ["react", "react-dom"] },
      server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), dirname(realpathSync("node_modules/pretendard"))] } },
    });
    await server.listen();
    browser = await browserEngine().launch();
    page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
    await platformFromAddress(page);
    await page.route("**/api/v1/**", route => route.fulfill({ status: 404, json: { code: "not_found" } }));
    await page.route("**/api/v1/access/me", route => route.fulfill({ json: { is_ops: true, entries: [] } }));
    await page.route("**/api/v1/attendance/days?*", route => route.fulfill({ json: board }));
    await page.route(`**/api/v1/attendance/people/${LEE}/month?*`, route => route.fulfill({ json: leeMonth }));
    await page.route("**/day-console-test*", route => route.fulfill({ contentType: "text/html", body: `<html lang="ko"><title>Day board</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
  }, 60_000);
  afterAll(async () => { await browser?.close(); await server?.close(); });

  return { page: () => page, url: () => `${server.resolvedUrls!.local[0]}day-console-test` };
}
