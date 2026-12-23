// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { afterAll, beforeAll, test } from "vitest";
import { expect as element } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { browserTestOptimizeDeps, chromium, type Browser, type Page } from "../../../lib/browser-test";

const [fixture] = Object.values(import.meta.glob<string>("./close-entity-exits.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let server: ViteDevServer;
let browser: Browser;
let page: Page;
let release = () => {};
beforeAll(async () => {
  server = await createServer({ configFile: false, cacheDir: ".cache/close-entity-exits-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), dirname(realpathSync("node_modules/pretendard"))] } },
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage();
  await page.route("**/close-entity-exits-test*", route => route.fulfill({ contentType: "text/html", body: `<html lang="en"><title>Entity exits</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
  const people = [{ id: "00000000-0000-4000-8000-000000000001", name: "Person 1" }, { id: "00000000-0000-4000-8000-000000000002", name: "Person 2" }];
  // The people read answers only when the test lets it, as a large entity's pages take a while.
  await page.route("**/api/v1/employees?**", async route => {
    await new Promise<void>(done => { release = done; });
    await route.fulfill({ json: { items: people, total: 2, next_cursor: null, roster_stamp: "a".repeat(64) } });
  });
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

test("a last day and reason chosen before the people read lands open the exits once it lands", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}close-entity-exits-test`);
  const day = page.getByRole("textbox", { name: /^Last working day/ });
  await day.fill("2027-01-29");
  await day.blur();
  await page.getByText("Business closure", { exact: true }).click();
  await element(page.getByRole("radio", { name: "Business closure" })).toBeChecked();
  release();
  await element(page.getByRole("button", { name: "Open exits for 2 employees", exact: true })).toBeEnabled();
}, 60_000);

// The job runs on the server whatever happens to this page's follow-up read: a read refused outright offers the press
// again, one with no clear answer offers a check. Either way it is that same job, never a second report of the same people.
test.each([
  { status: 429, again: "Check existing report", sends: 1 },
  { status: 503, again: "Check whether it was recorded", sends: 2 },
])("a second press after the progress read answers $status follows the same job", async ({ status, again, sends }) => {
  const job = { id: "00000000-0000-4000-8000-000000000010", act: "exit_report", state: "running", total: 2, done: 1, refused: 0, pending: 1, created_at: "2027-01-28T00:00:00Z", started_at: "2027-01-28T00:00:00Z" };
  const people = [{ id: "00000000-0000-4000-8000-000000000001", name: "Person 1" }, { id: "00000000-0000-4000-8000-000000000002", name: "Person 2" }];
  const keys: (string | undefined)[] = [];
  let reads = 0;
  await page.route("**/api/v1/employees?**", route => route.fulfill({ json: { items: people, total: 2, next_cursor: null, roster_stamp: "a".repeat(64) } }));
  await page.route("**/api/v1/hr/exit-cases/bulk", route => { keys.push(route.request().headers()["idempotency-key"]); return route.fulfill({ status: 202, json: job }); });
  await page.route("**/api/v1/requests/*", route => route.fulfill({ json: { id: "request", state: "APPLIED", masked: false } }));
  await page.route(`**/api/v1/employees/bulk-jobs/${job.id}`, route => ++reads === 1
    ? route.fulfill({ status, json: { error: { code: "try_later", message: "Try again" } } })
    : route.fulfill({ json: { ...job, state: "done", done: 2, pending: 0, finished_at: "2027-01-28T00:00:05Z" } }));
  await page.goto(`${server.resolvedUrls!.local[0]}close-entity-exits-test`);
  const day = page.getByRole("textbox", { name: /^Last working day/ });
  await day.fill("2027-01-29");
  await day.blur();
  await page.getByText("Business closure", { exact: true }).click();
  await page.getByRole("button", { name: "Open exits for 2 employees", exact: true }).click();
  await page.getByRole("button", { name: again, exact: true }).click({ timeout: 8000 });
  await element(page.getByRole("status").filter({ hasText: "2 reported" })).toBeVisible();
  element(keys).toHaveLength(sends);
  element(keys[0]).toBeTruthy();
  element(new Set(keys).size).toBe(1);
}, 60_000);
