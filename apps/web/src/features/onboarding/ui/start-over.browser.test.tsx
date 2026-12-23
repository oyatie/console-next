// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect, type Route } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { chromium, openBrowserTestPage, type Browser, type Page } from "../../../lib/browser-test";
import { pickerTestServer } from "../../../ui/server-picker/browser-test";

let server: Awaited<ReturnType<typeof pickerTestServer>>;
let browser: Browser;
let page: Page;
let url: string;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await pickerTestServer("setup-start-over", `
    import { createElement as h } from 'react';
    import { createRoot } from 'react-dom/client';
    import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
    import { loadCatalog } from '@console/i18n';
    import { StartOverDialog } from '/apps/web/src/features/onboarding/ui/start-over.tsx';
    import '/apps/web/src/app.css';
    await loadCatalog('ko');
    const started = (id) => { document.getElementById('done').textContent = id; };
    createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() },
      h(StartOverDialog, { onClose: () => {}, onStarted: started }), h('output', { id: 'done' })));
  `);
  browser = await chromium.launch();
  page = await browser.newPage({ viewport: { width: 1280, height: 900 } });
  url = `http://localhost:${(server.httpServer!.address() as { port: number }).port}/setup-start-over`;
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

const before = { runs: 1, people: 4, legal_entities: 2, workplaces: 2, departments: 1 };
// Another admin's import lands between the dialog's read and the click.
const after = { runs: 2, people: 804, legal_entities: 2, workplaces: 2, departments: 1 };

test("counts that changed after the dialog read them are refused, read again in the same dialog, and sent the next time", async () => {
  let counts = before;
  const sent: unknown[] = [];
  await page.route("**/api/v1/**", (route) => route.fulfill({ status: 404, json: { code: "not_found" } }));
  await page.route("**/api/v1/employees/setup-start-over", (route: Route) => {
    if (route.request().method() === "GET") return route.fulfill({ json: { counts, job: null } });
    const shown = route.request().postDataJSON();
    sent.push(shown);
    if (JSON.stringify(shown) !== JSON.stringify(counts))
      return route.fulfill({ status: 409, json: { error: { code: "setup_start_over_counts_changed", message: "changed" } } });
    return route.fulfill({ status: 202, json: { id: "j-1", state: "done", counts, progress: counts, error: null, requested_at: "2026-12-16T00:00:00Z", finished_at: "2026-12-16T00:00:01Z" } });
  });
  const confirm = page.getByRole("button", { name: t("setupStartOver.confirm"), exact: true });
  await openBrowserTestPage(page, url, page.getByText(t("setupStartOver.people", { count: 4 })));
  counts = after;
  await confirm.click();
  await expect(page.getByText(t("common.failed.code.setup_start_over_counts_changed"))).toBeVisible();
  await expect(page.getByText(t("setupStartOver.people", { count: 804 }))).toBeVisible();
  await expect(page.locator("#done")).toBeEmpty();
  await confirm.click();
  await expect(page.locator("#done")).toHaveText("j-1");
  expect(sent).toEqual([before, after]);
}, 60_000);
