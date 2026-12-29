// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { openBrowserTestPage, startHarness, dropRoutes } from "../../../lib/browser-test";

// A finished run's result reads its apply job only for the rows that apply held back: a run that held none is drawn from
// the run alone.
const HARNESS_CODE = `
import { createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from '@tanstack/react-router';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { DoneStep } from '/apps/web/src/features/import/ui/done-step.tsx';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
await loadCatalog('ko');
const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ['/'] }) });
createRoot(document.getElementById('root')).render(
  createElement(RouterContextProvider, { router },
    createElement(QueryClientProvider, { client: new QueryClient({ defaultOptions: { queries: { retry: false } } }) },
      createElement(DoneStep, { runId: new URLSearchParams(location.search).get('run'), shellActions: new URLSearchParams(location.search).has('shell') }))),
);
`;

const run = (id: string, skipped: number, held = 0) => ({
  id, allowed: [], rollback: { pending_request: null, refusal_code: null, job: null, window_days: 7, window_until: null, mode: "GOVERNED" },
  status: "APPLIED", source_filename: "synthetic.xlsx", apply_job_state: "done", applied_at: "2026-10-01T02:00:00Z", applied_by: null,
  created_at: "2026-10-01T02:00:00Z", rolled_back_at: null, rolled_back_by: null, rollback_reason_code: null, rollback_note: null,
  apply_summary: { input_rows: 3, inserted: 3 - skipped, updated: 0, skipped, ...(held && { held_changes: held }), companies: [] },
});

/** Opens the result of a run that held back `skipped` rows and `held` changes; returns how many times it read the apply job. */
async function open(id: string, skipped: number, held = 0) {
  let reads = 0;
  await dropRoutes(h.page);
  // Routes added later answer first: every other read is refused, then the run and its job are served.
  await h.page.route("**/api/v1/**", (r) => r.fulfill({ status: 404, json: { code: "not_found", message: "not found" } }));
  await h.page.route(`**/api/v1/employee-import-runs/${id}`, (r) => r.fulfill({ json: run(id, skipped, held) }));
  await h.page.route(`**/api/v1/employees/import/${id}/apply`, (r) => {
    reads++;
    return r.fulfill({ json: { run_id: id, state: "done", total: 3, done: 3, report: { input_rows: 3, inserted: 3 - skipped, updated: 0, skipped, companies: [], skipped_rows: Array.from({ length: skipped }, (_, i) => ({ sheet: "S1", row: i + 2, source_key: `S1:${i + 2}`, outcome: "skipped" })), held_rows: Array.from({ length: held }, (_, i) => ({ sheet: "S1", row: i + 2, source_key: `S1:${i + 2}`, name: `Person ${i}`, outcome: "unchanged", deferred: [{ field: "org_unit", from: "Sales", to: "Finance", route: "lifecycle_transfer" }] })) } } });
  });
  await openBrowserTestPage(h.page, `${h.url}?run=${id}`, h.page.locator("#import-done"));
  // An apply read would start as the run is drawn: a second is enough for it to show.
  await h.page.waitForTimeout(1000);
  return reads;
}

let h: Awaited<ReturnType<typeof startHarness>>;

beforeAll(async () => {
  await loadCatalog("ko");
  h = await startHarness("done-step-reads", HARNESS_CODE);
}, 60_000);

afterAll(() => h?.close());

test("a finished run that held no rows is drawn without reading its apply job", async () => {
  expect(await open("run-none", 0)).toBe(0);
  await expect(h.page.locator("#import-done")).toHaveText(t("import.done.title"));
}, 60_000);

test("a finished run that held rows reads its apply job to list them", async () => {
  expect(await open("run-held", 2)).toBeGreaterThan(0);
  await expect(h.page.getByText(t("import.done.skipped", { count: 2 }), { exact: false }).first()).toBeVisible();
}, 60_000);

test("a finished run that wrote every row but held a change reads its apply job to list it", async () => {
  expect(await open("run-changes", 0, 1)).toBeGreaterThan(0);
  await expect(h.page.getByText("Sales → Finance")).toBeVisible();
}, 60_000);

test("a finished run's result lets this browser's kept job of it go", async () => {
  await open("run-kept", 0);
  await h.page.evaluate(() => localStorage.setItem("console.import.applyJob", JSON.stringify({ runId: "run-kept", digest: "d" })));
  await open("run-kept", 0);
  await expect.poll(() => h.page.evaluate(() => localStorage.getItem("console.import.applyJob"))).toBeNull();
}, 60_000);

test("a scoped import shows its visible count without reading the full job or related records", async () => {
  const id = "scoped";
  const otherReads: string[] = [];
  // Unmount the previous run before watching requests. Its query retries
  // belong to that page even if they arrive during this test's setup.
  await h.page.goto("about:blank");
  await dropRoutes(h.page);
  await h.page.route("**/api/v1/**", (route) => {
    otherReads.push(new URL(route.request().url()).pathname);
    return route.fulfill({ status: 403, json: {} });
  });
  await h.page.route(`**/api/v1/employee-import-runs/${id}`, (route) =>
    route.fulfill({ json: { ...run(id, 0), scope_limited: true } }));
  await openBrowserTestPage(h.page, `${h.url}?run=${id}`, h.page.locator("#import-done"));
  await expect(h.page.getByText(t("importRollback.runs.visible", { count: 3 }))).toBeVisible();
  await expect(h.page.getByText("synthetic.xlsx")).toHaveCount(0);
  await expect(h.page.getByRole("button")).toHaveCount(0);
  const roster = h.page.getByRole("link", { name: t("import.viewEmployees"), exact: true });
  await expect(roster).toBeVisible();
  await openBrowserTestPage(h.page, `${h.url}?run=${id}&shell`, h.page.locator("#import-done"));
  await expect(roster).toHaveCount(0);
  await expect(h.page.getByText(t("importRollback.runs.visible", { count: 3 }))).toBeVisible();
  expect(otherReads).toEqual([]);
}, 60_000);
