// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { afterAll, beforeAll } from "vitest";
import type { Page, Route } from "@playwright/test";
import { loadCatalog } from "@console/i18n";
import { createServer, type ViteDevServer } from "vite";
import type { components } from "@console/api/schema";
import { browserEngine, browserTestOptimizeDeps, type Browser, dropRoutes, platformFromAddress } from "../../../lib/browser-test";

const [fixtureUrl] = Object.values(import.meta.glob<string>("./month-tab.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));

export type Month = components["schemas"]["AttendanceMonthGrid"];
export const days = (m: string) => Array.from({ length: new Date(Date.UTC(Number(m.slice(0, 4)), Number(m.slice(5)), 0)).getUTCDate() }, (_, i) => `${m}-${String(i + 1).padStart(2, "0")}`);
const weekday = (date: string) => ![0, 6].includes(new Date(`${date}T00:00:00Z`).getUTCDay());
export const person = (m: string, n: number, name: string, number: string, scheduled: boolean): Month["rows"][number] => ({
  employee_id: `00000000-0000-4000-8000-00000000000${n}`, employee_number: number, name, own: false, month_state: { state: "OPEN" },
  cells: days(m).map((date) => scheduled
    ? { date, plan_kind: weekday(date) ? "WORK" : "WEEKLY_HOLIDAY", recognised: 0, unrecognised: 0, not_worked: 0 }
    : { date, plan_kind: "NO_SCHEDULE", recognised: 0, unrecognised: 0, not_worked: 0, marks: ["NO_SCHEDULE"] }),
  totals: { recognised: 0, approved: 0, unrecognised: 0, not_worked: 0, blocking: scheduled ? 0 : days(m).length, decision: 0 },
});
// A month read before Kim's schedule was assigned, and after. Kim sorts first by number, so their exceptions lead the
// list only in the old read.
export const month = (m: string, assigned: boolean): Month => ({
  month: m, people_total: 2, work_pattern_summary: assigned ? "Office 09-18" : null,
  rows: [person(m, 1, "Kim", "E-000001", assigned), person(m, 2, "Lee", "GN-0101", false)],
});

export type Cell = Month["rows"][number]["cells"][number];
// December as the server answers it: Kim and Lee each with no record on the 1st and 2nd (blocking), with those 1sts
// saved, or with Kim's 1st kept past the schedule unapproved (a decision, and time outside the schedule).
export const noRecord: Partial<Cell> = { marks: ["NO_RECORD"] };
export const saved: Partial<Cell> = { entry_id: "00000000-0000-4000-8000-0000000000e1", entry_kind: "TIMES", segments: [{ start: 540, end: 1080 }], recognised: 480 };
export const excess: Partial<Cell> = { ...saved, segments: [{ start: 540, end: 1152 }], unrecognised: 72, marks: ["UNAPPROVED_EXCESS"] };
export const december = (first: { Kim: Partial<Cell>; Lee: Partial<Cell> }) => (m: string): Month => ({
  month: m, people_total: 2, work_pattern_summary: "Office 09-18",
  rows: (["Kim", "Lee"] as const).map((name, i) => {
    const on: Record<string, Partial<Cell>> = { [`${m}-01`]: first[name], [`${m}-02`]: noRecord };
    const cells = days(m).map((date) => ({ date, plan_kind: weekday(date) ? "WORK" : "WEEKLY_HOLIDAY", recognised: 0, unrecognised: 0, not_worked: 0, ...on[date] }) as Cell);
    const sum = (k: "recognised" | "unrecognised") => cells.reduce((n, c) => n + c[k], 0);
    const marked = (mark: string) => cells.filter((c) => c.marks?.includes(mark as never)).length;
    return {
      employee_id: `00000000-0000-4000-8000-00000000000${i + 1}`, employee_number: ["E-000001", "GN-0101"][i], name, own: false, month_state: { state: "OPEN" }, cells,
      totals: { recognised: sum("recognised"), approved: 0, unrecognised: sum("unrecognised"), not_worked: 0, blocking: marked("NO_RECORD"), decision: marked("UNAPPROVED_EXCESS") },
    };
  }),
});
export const unrecorded = december({ Kim: noRecord, Lee: noRecord });

/** Serves the month tab to a browser for the tests of one file, over months of two people. `cache` is the file's own. */
export function serveMonthTab(cache: string) {
  let server: ViteDevServer;
  let browser: Browser;
  let page: Page;
  beforeAll(async () => {
    await loadCatalog("ko");
    server = await createServer({
      configFile: false, cacheDir: cache, logLevel: "error",
      define: { "process.env.VIRT_ON": "true" },
      optimizeDeps: browserTestOptimizeDeps,
      resolve: { dedupe: ["react", "react-dom"] },
      server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), dirname(realpathSync("node_modules/pretendard"))] } },
    });
    await server.listen();
    browser = await browserEngine().launch();
    page = await browser.newPage({ viewport: { width: 1280, height: 720 } });
    await platformFromAddress(page);
  }, 60_000);
  afterAll(async () => {
    await browser?.close();
    await server?.close();
  });

  /** The tab over a held server whose answers `read` draws, for an after-close filter at once: each month's first read answers at once; later ones, and the first of `heldMonth`, wait for `release`. */
  async function open(search: string, width = 1280, heldMonth?: string, read: (m: string, again: boolean, after: string | null) => Month = month, second?: Month) {
    await dropRoutes(page);
    await page.setViewportSize({ width, height: 720 });
    const reads: string[] = [];
    const held: (() => void)[] = [];
    const release = () => held.splice(0).forEach((go) => go());
    await page.route("**/api/v1/**", (route) => route.fulfill({ status: 404, json: { code: "not_found" } }));
    await page.route("**/api/v1/access/me", (route) => route.fulfill({ json: { is_ops: false, entries: [["exceptions", "edit"], ["attendance", "edit"], ["hr_basic", "view"]].map(([domain, level]) => ({ grant_id: domain, domain, level, enforcement: "ENFORCED", scope: { kind: "TENANT" } })) } }));
    await page.route("**/api/v1/attendance/month?*", async (route: Route) => {
      const asked = new URL(route.request().url()).searchParams, m = asked.get("month")!, after = asked.get("clock_difference");
      if (after) return route.fulfill({ json: { ...read(m, false, after), next_cursor: null } });
      if (second && asked.has("cursor")) return route.fulfill({ json: { ...second, next_cursor: null } });
      reads.push(m);
      const again = reads.filter((r) => r === m).length > 1;
      if (again || m === heldMonth) await new Promise<void>((go) => held.push(go));
      // November's old read says it has a second page, which a kept December must not offer to load.
      await route.fulfill({ json: { ...read(m, again, null), next_cursor: second || (m === "2026-11" && !again) ? "page-2" : null } });
    });
    if (second) await page.route("**/api/v1/attendance/people/*/month?*", (route) => heldMonth === "person" ? void held.push(() => void route.fulfill({ json: {} })) : route.fulfill({ json: {} }));
    await page.route("**/month-tab-test*", (route) => route.fulfill({
      contentType: "text/html",
      // Each test is a browser tab of its own.
      body: `<html lang="ko"><script>sessionStorage.clear()</script><div id="root"></div><script type="module" src="${fixtureUrl}"></script></html>`,
    }));
    await page.goto(`${server.resolvedUrls!.local[0]}month-tab-test?${search}`);
    const readsOf = (m: string) => reads.filter((r) => r === m).length;
    return { readsOf, release };
  }

  return { open, page: () => page };
}
