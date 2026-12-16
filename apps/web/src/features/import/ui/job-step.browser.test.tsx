// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { openBrowserTestPage, startHarness } from "../../../lib/browser-test";

// The job a screen follows is kept in this browser until the server answers that it is gone. A fault reading it (the
// app's retries spent) keeps it, so a reload re-attaches to the job's result.
const HARNESS_CODE = `
import { createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from '@tanstack/react-router';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { JobStep } from '/apps/web/src/features/import/ui/job-step.tsx';
import { keptJob } from '/apps/web/src/features/import/domain/job.ts';
import { queryDefaults } from '/apps/web/src/lib/react/query-defaults.ts';
import { useQuery } from '@tanstack/react-query';
import { modulesQuery } from '/apps/web/src/reference/onboarding/api.ts';
import { railRefreshed } from '/apps/web/src/lib/query.ts';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
await loadCatalog('ko');
const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ['/'] }) });
const kept = keptJob();
const outcome = (v) => document.body.setAttribute('data-outcome', v);
// The shell's menu read, shown as the shell keeps it on screen; the menu redraws it on each railRefreshed revision.
const Menu = () => (useQuery(modulesQuery), null);
const done = () => (document.body.setAttribute('data-rail', String(railRefreshed.get())), outcome('done'));
createRoot(document.getElementById('root')).render(kept
  ? createElement(RouterContextProvider, { router },
      createElement(QueryClientProvider, { client: new QueryClient({ defaultOptions: { queries: queryDefaults } }) },
        createElement(Menu), createElement(JobStep, { runId: kept.runId, onDone: done, onFailed: () => outcome('failed') })))
  : createElement('p', { id: 'no-job' }, 'no job'));
`;

const RUN = "run-kept";
const KEY = "console.import.applyJob";
const report = { input_rows: 2, inserted: 2, updated: 0, skipped: 0, companies: [] };
const done = { run_id: RUN, state: "done", dry_run_digest: "d", requested_by: "u", total: 2, done: 2, report };

/** Keeps RUN in this browser and opens the job step on it; `answer` serves each job read in turn. Returns the read count. */
async function follow(answer: (n: number) => { status: number; json: object }, routes?: () => Promise<void>) {
  const reads = { n: 0 };
  await h.page.unrouteAll();
  await h.page.route("**/api/v1/**", (r) => r.fulfill({ status: 404, json: { code: "not_found", message: "not found" } }));
  await h.page.route(`**/api/v1/employees/import/${RUN}/apply`, (r) => r.fulfill(answer(++reads.n)));
  await routes?.();
  await openBrowserTestPage(h.page, h.url, h.page.locator("#no-job, #import-job"));
  await h.page.evaluate(({ k, run }) => localStorage.setItem(k, JSON.stringify({ runId: run, digest: "d" })), { k: KEY, run: RUN });
  await openBrowserTestPage(h.page, h.url, h.page.locator("#import-job"));
  return reads;
}

const kept = () => h.page.evaluate((k) => localStorage.getItem(k), KEY);

let h: Awaited<ReturnType<typeof startHarness>>;

beforeAll(async () => {
  await loadCatalog("ko");
  h = await startHarness("job-step", HARNESS_CODE);
}, 60_000);

afterAll(() => h?.close());

test("three faults reading the job keep it and offer a retry; a reload then re-attaches to its result", async () => {
  const reads = await follow((n) => (n <= 3 ? { status: 503, json: { code: "unavailable", message: "unavailable" } } : { status: 200, json: done }));
  await expect(h.page.getByRole("button", { name: t("common.retry") })).toBeVisible({ timeout: 15_000 });
  expect(reads.n).toBe(3);
  expect(await h.page.locator("body").getAttribute("data-outcome")).toBeNull();
  expect(await kept()).not.toBeNull();
  await h.page.reload();
  await expect(h.page.locator("body")).toHaveAttribute("data-outcome", "done");
}, 60_000);

test("a throttle reading the job is a fault, not an answer: the job is kept", async () => {
  await follow(() => ({ status: 429, json: { code: "rate_limited", message: "slow down" } }));
  await expect(h.page.getByRole("button", { name: t("common.retry") })).toBeVisible({ timeout: 15_000 });
  expect(await kept()).not.toBeNull();
}, 60_000);

test("the server answering that the job is gone lets it go", async () => {
  await follow(() => ({ status: 404, json: { code: "not_found", message: "no apply was started for this run" } }));
  await expect(h.page.locator("body")).toHaveAttribute("data-outcome", "failed");
  expect(await kept()).toBeNull();
}, 60_000);

test("a finished job lands the menu it made ready with its report: its entries are drawn when the report shows", async () => {
  const modules = { n: 0 };
  const ready = (attendance: boolean) => [{ key: "attendance", ready: attendance, unblock: attendance ? null : "register_employee" }];
  // The import created the first people: the menu read after the job ends says attendance is ready, a moment later.
  await follow(() => ({ status: 200, json: done }), async () => {
    await h.page.route("**/api/v1/onboarding/modules", async (r) => {
      if (++modules.n > 1) await new Promise((wait) => setTimeout(wait, 300));
      await r.fulfill({ json: ready(modules.n > 1) });
    });
  });
  await expect(h.page.locator("body")).toHaveAttribute("data-outcome", "done");
  expect(modules.n).toBe(2);
  expect(await h.page.locator("body").getAttribute("data-rail")).toBe("1");
}, 60_000);
