// SPDX-License-Identifier: LicenseRef-Proprietary
import { resolve } from "node:path";
import { realpathSync } from "node:fs";
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { browserTestOptimizeDeps, chromium, selectTrigger, type Browser, type Page } from "../../../lib/browser-test";
import { loadCatalog, t } from "@console/i18n";
import { filingTask } from "../../../../../../e2e/mock/filings";
import { filingLabel } from "../present";

let server: ViteDevServer;
let browser: Browser;
let page: Page;
const task = { ...filingTask, can_record_sensitive_facts: true, basis: { ...filingTask.basis!, exclusions: [{ type: "SHORT_HOURS" }, { type: "INCOME" }] } };
// The recorded hours the completion form starts from; the days exception folds a work days field into the additional facts.
const recorded = { ...filingTask, basis: { ...filingTask.basis!, exclusions: [{ type: "SHORT_HOURS", days_exception: 8 }] }, applicability_facts: { monthly_hours: 160 } };
const pages: Record<string, string> = {
  "filing-facts-test": `
    import {createElement, useState} from 'react'; import {createRoot} from 'react-dom/client';
    import {loadCatalog} from '@console/i18n';
    import {FilingFactsFields} from '/apps/web/src/features/statutory/ui/filing-facts.tsx';
    import '/apps/web/src/app.css';
    await loadCatalog('ko');
    const task=${JSON.stringify(task)};
    function Facts() { const [facts, setFacts] = useState({}); window.facts = facts; return createElement(FilingFactsFields, {task, facts, onChange: setFacts}); }
    createRoot(document.getElementById('root')).render(createElement(Facts));
  `,
  "filing-complete-test": `
    import {createElement} from 'react'; import {createRoot} from 'react-dom/client';
    import {QueryClient, QueryClientProvider} from '@tanstack/react-query';
    import {loadCatalog} from '@console/i18n';
    import {FilingComplete} from '/apps/web/src/features/statutory/ui/filing-complete.tsx';
    import '/apps/web/src/app.css';
    await loadCatalog('ko');
    const task=${JSON.stringify(recorded)};
    createRoot(document.getElementById('root')).render(createElement(QueryClientProvider, {client: new QueryClient({defaultOptions: {queries: {retry: false}}})},
      createElement(FilingComplete, {task, onClose() {}, onDone() {}})));
  `,
};
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({ configFile: false, cacheDir: ".cache/filing-facts-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{ name: "filing-facts-test", resolveId: id => id.startsWith("/") && id.slice(1, -3) in pages && id.endsWith(".js") ? `\0${id.slice(1, -3)}` : undefined,
      load: id => id.startsWith("\0") ? pages[id.slice(1)] : undefined,
      configureServer: vite => { vite.middlewares.use((req, res, next) => {
        const name = req.url?.slice(1) ?? "";
        if (!(name in pages)) return next();
        res.setHeader("Content-Type", "text/html"); res.end(`<html lang="ko"><div id="root"></div><script type="module" src="/${name}.js"></script></html>`);
      }); },
    }],
  });
  await server.listen(); browser = await chromium.launch(); page = await browser.newPage();
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

const fact = (key: string) => page.evaluate(k => (window as unknown as { facts: Record<string, unknown> }).facts[k] ?? null, key);

test.each(["monthly_hours", "monthly_income_won"])("a keystroke %s cannot read keeps the typed text, says why and leaves the fact empty until it reads", async key => {
  await page.goto(`${server.resolvedUrls!.local[0]}filing-facts-test`);
  const field = page.getByRole("spinbutton", { name: filingLabel(key) });
  await field.pressSequentially("40");
  expect(await fact(key)).toBe(40);
  await field.press("x");
  await expect(field).toHaveValue("40x");
  expect(await fact(key)).toBeNull();
  await field.blur();
  await expect(field).toHaveValue("40x");
  await expect(page.getByText(t("uiField.badInput"), { exact: true })).toBeVisible();
  await field.click();
  await field.press("End");
  await field.press("Backspace");
  await expect(field).toHaveValue("40");
  await expect(page.getByText(t("uiField.badInput"), { exact: true })).toHaveCount(0);
  expect(await fact(key)).toBe(40);
});

// The latest filing answers with the same version, so only the facts can hold the preview.
const filings = (url: URL) => url.pathname === "/api/v1/statutory/insurance-filings";
const openCompletion = async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}filing-complete-test`);
  await selectTrigger(page, t("statutory.resolution")).click();
  await page.getByRole("option", { name: t("statutory.complete"), exact: true }).click();
  const date = page.getByRole("textbox", { name: t("statutory.completedOn") });
  await date.fill("2026-09-02");
  await date.press("Tab");
};

test("the completion form opens no preview while a fact field holds text it cannot read, and opens one once it reads", async () => {
  await page.route(filings, route => route.fulfill({ json: { items: [recorded], total: 1, pending: 1, next: null } }));
  try {
    await openCompletion();
    const hours = page.getByRole("spinbutton", { name: filingLabel("monthly_hours") });
    await expect(hours).toHaveValue("160");
    await hours.click();
    await hours.press("End");
    await hours.press("x");
    const preview = page.getByRole("button", { name: t("statutory.preview"), exact: true });
    await preview.click();
    await expect(hours).toHaveValue("160x");
    await expect(page.getByText(t("uiField.badInput"), { exact: true })).toBeVisible();
    await expect(page.getByRole("button", { name: t("statutory.complete"), exact: true })).toHaveCount(0);
    await hours.click();
    await hours.press("End");
    await hours.press("Backspace");
    await expect(hours).toHaveValue("160");
    await preview.click();
    await expect(page.getByRole("button", { name: t("statutory.complete"), exact: true })).toBeVisible();
  } finally {
    await page.unroute(filings);
  }
});

test("a held preview opens the additional facts that fold the field it cannot read", async () => {
  await page.route(filings, route => route.fulfill({ json: { items: [recorded], total: 1, pending: 1, next: null } }));
  try {
    await openCompletion();
    const more = page.getByText(t("statutory.additionalFacts"), { exact: true });
    const days = page.getByRole("spinbutton", { name: filingLabel("work_days") });
    const preview = page.getByRole("button", { name: t("statutory.preview"), exact: true });
    await more.click();
    await days.fill("8x");
    await more.click();
    await expect(days).toBeHidden();
    await preview.click();
    await expect(days).toBeVisible();
    await expect(days).toHaveValue("8x");
    await expect(page.getByRole("button", { name: t("statutory.complete"), exact: true })).toHaveCount(0);
    // Folded again after a held preview, the next press opens it again.
    await more.click();
    await expect(days).toBeHidden();
    await preview.click();
    await expect(days).toBeVisible();
    // Once the field reads, the section stays open under the caret.
    await days.click();
    await days.press("End");
    await days.press("Backspace");
    await expect(days).toHaveValue("8");
    await expect(days).toBeVisible();
  } finally {
    await page.unroute(filings);
  }
});
