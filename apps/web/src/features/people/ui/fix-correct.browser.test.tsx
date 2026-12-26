// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { chromium, openBrowserTestPage, type Browser, type Page } from "../../../lib/browser-test";
import { commitLabel } from "../../../ui/composer/actions";
import { pickerTestServer } from "../../../ui/server-picker/browser-test";

const PERSON = "00000000-0000-4000-8000-000000000001";
let server: Awaited<ReturnType<typeof pickerTestServer>>;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  // The correction of one hire date, in a company still setting up: no reason and no passkey is asked.
  server = await pickerTestServer("people-fix-correct", `
    import { createElement as h } from 'react';
    import { createRoot } from 'react-dom/client';
    import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
    import { loadCatalog } from '@console/i18n';
    import { FixCorrect } from '/apps/web/src/features/people/ui/fix-correct.tsx';
    import '/apps/web/src/app.css';
    await loadCatalog('ko');
    const none = { data: undefined };
    const card = { e: { id: '${PERSON}', name: 'Kim', employee_number: 'E-1', hire_date: '2024-01-01', updated_at: '2026-12-01T00:00:00Z' },
      d: { classification: {}, employment: null }, register: none, facts: none, personal: none, title: () => undefined, place: { entity: 'Example', workplace: null, path: [] }, setup: true };
    createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() },
      h(FixCorrect, { c: card, field: 'hire_date', onClose: () => {}, onDone: () => { document.title = 'corrected'; } })));
  `);
  browser = await chromium.launch();
  page = await browser.newPage({ viewport: { width: 1280, height: 900 } });
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

test("a hire date refused because the period is in use says so, blames nobody and can be sent again as typed", async () => {
  const sent: unknown[] = [];
  await page.route("**/api/v1/**", (route) => route.fulfill({ status: 404, json: { error: { code: "not_found", message: "none" } } }));
  await page.route(`**/api/v1/employees/${PERSON}`, (route) => {
    if (route.request().method() !== "PATCH") return route.fallback();
    sent.push(route.request().postDataJSON());
    if (sent.length === 1) return route.fulfill({ status: 503, headers: { "retry-after": "5" }, json: { error: { code: "period_busy", message: "service temporarily unavailable" } } });
    return route.fulfill({ json: { applied: ["hire_date"], pending: [], updated_at: "2026-12-02T00:00:00Z" } });
  });
  const value = page.locator("#fix-value input").first();
  await openBrowserTestPage(page, `http://localhost:${(server.httpServer!.address() as { port: number }).port}/people-fix-correct`, value);
  await value.fill("2024-02-01");
  const commit = page.getByRole("button", { name: commitLabel({ kind: "profile", mode: "correct", count: 1 }), exact: true });
  await commit.click();
  await expect(page.getByText(t("common.failed.code.period_busy"))).toBeVisible();
  await expect(page.locator("#fix-conflict")).toHaveCount(0);
  await commit.click();
  await expect(page).toHaveTitle("corrected");
  expect(sent).toHaveLength(2);
  expect(sent[1]).toEqual(sent[0]);
});
