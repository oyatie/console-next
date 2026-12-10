// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { afterAll, beforeAll, test } from "vitest";
import { expect as element } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import type { components } from "@console/api/schema";
import { loadCatalog, t } from "@console/i18n";
import { browserEngine, browserTestOptimizeDeps, openBrowserTestPage, type Browser, type Page, platformFromAddress } from "../../../lib/browser-test";

const [fixture] = Object.values(import.meta.glob<string>("./day-console-view.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
const marks = { blocking: 1, decision: 0, info: 0 };
// One person with no record for the day, whose day is typed in place on the board.
const board: components["schemas"]["AttendanceDayBoard"] = {
  date: "2026-11-16", judged: true, marks,
  ledger: { people: 1, no_schedule: 0, rest: 0, normal: 0, no_record: 1, pending: 0, missing_out: 0, absent: 0, outside: 0, trip: 0, late_or_early: 0 },
  groups: [{ workplace_id: "00000000-0000-4000-8000-0000000000a1", name: "Head office", people: 1, normal: 0, no_schedule: 0, marks, hidden: 0, rows: [{
    employee_id: "00000000-0000-4000-8000-000000000001", employee_number: "E-1", name: "Kim", own: false, month_state: { state: "OPEN" },
    day: { date: "2026-11-16", plan: { kind: "WORK", holiday_work: false, shift: { start: 540, end: 1080, breaks: [] } }, marks: ["NO_RECORD"],
      recognition: { recorded: 0, recognised: 0, regular: 0, approved: 0, early_unrecognised: 0, late_unrecognised: 0, late_in: 0, early_out: 0, away: 0, approval_unused: 0 } },
  }] }],
};

let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({ configFile: false, cacheDir: ".cache/vite-day-console-test", logLevel: "error",
    optimizeDeps: { ...browserTestOptimizeDeps, entries: ["apps/web/src/features/attendance/ui/day-console-view.browser-fixture.tsx"] },
    resolve: { dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), dirname(realpathSync("node_modules/pretendard"))] } },
  });
  await server.listen();
  browser = await browserEngine().launch();
  page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  await platformFromAddress(page);
  await page.route("**/api/v1/**", route => route.fulfill({ status: 404, json: { code: "not_found" } }));
  await page.route("**/api/v1/attendance/days?*", route => route.fulfill({ json: board }));
  await page.route("**/day-console-test*", route => route.fulfill({ contentType: "text/html", body: `<html lang="ko"><title>Day board</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

// The save takes Command or Control, as the month grid's does; its cap names the key this system's keyboard has.
test.each([{ platform: "Win32", cap: "Ctrl+S", chord: "Control+s" }, { platform: "MacIntel", cap: "⌘S", chord: "Meta+s" }])("on $platform the day board's save shows $cap, announces its chord, and the chord opens the save pane from the typed day", async ({ platform, cap, chord }) => {
  const field = page.getByRole("textbox", { name: t("attendanceRecords.board.record", { name: "Kim" }), exact: true });
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}day-console-test?platform=${platform}`, field);
  await field.fill("9-18");
  const save = page.getByRole("button", { name: t("attendanceRecords.toolbar.save"), exact: true });
  await element(save.locator("kbd")).toHaveText(cap);
  // The cap is hidden from assistive technology, so the button names its chord itself.
  await element(save).toHaveAttribute("aria-keyshortcuts", "Meta+S Control+S");
  await page.keyboard.press(chord);
  await element(page.getByRole("complementary", { name: t("attendanceRecords.save.title", { count: 1 }), exact: true })).toBeVisible();
}, 60_000);
