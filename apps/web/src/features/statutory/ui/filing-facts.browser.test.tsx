// SPDX-License-Identifier: LicenseRef-Proprietary
import { resolve } from "node:path";
import { realpathSync } from "node:fs";
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { browserTestOptimizeDeps, chromium, type Browser, type Page } from "../../../lib/browser-test";
import { loadCatalog, t } from "@console/i18n";
import { filingTask } from "../../../../../../e2e/mock/filings";
import { filingLabel } from "../present";

let server: ViteDevServer;
let browser: Browser;
let page: Page;
const task = { ...filingTask, can_record_sensitive_facts: true, basis: { ...filingTask.basis!, exclusions: [{ type: "SHORT_HOURS" }, { type: "INCOME" }] } };
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({ configFile: false, cacheDir: ".cache/filing-facts-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{ name: "filing-facts-test", resolveId: id => id === "/filing-facts-test.js" ? "\0filing-facts-test" : undefined,
      load: id => id === "\0filing-facts-test" ? `
        import {createElement, useState} from 'react'; import {createRoot} from 'react-dom/client';
        import {loadCatalog} from '@console/i18n';
        import {FilingFactsFields} from '/apps/web/src/features/statutory/ui/filing-facts.tsx';
        import '/apps/web/src/app.css';
        await loadCatalog('ko');
        const task=${JSON.stringify(task)};
        function Facts() { const [facts, setFacts] = useState({}); window.facts = facts; return createElement(FilingFactsFields, {task, facts, onChange: setFacts}); }
        createRoot(document.getElementById('root')).render(createElement(Facts));
      ` : undefined,
      configureServer: vite => { vite.middlewares.use((req, res, next) => {
        if (req.url !== "/filing-facts-test") return next();
        res.setHeader("Content-Type", "text/html"); res.end('<html lang="ko"><div id="root"></div><script type="module" src="/filing-facts-test.js"></script></html>');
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
