// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { resolve } from "node:path";
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { createServer, type ViteDevServer } from "vite";
import { browserEngine, browserTestOptimizeDeps, openBrowserTestPage, type Browser, type Page } from "../../../lib/browser-test";

// A value the catalog matched without asking is listed so it can be overridden: in the Console look, choosing its row opens
// its answer in the inspector, as a served question's does.
const HARNESS_CODE = `
import { createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { DryRunStep } from '/apps/web/src/features/import/ui/dryrun-step.tsx';
import { ImportConsoleInspector } from '/apps/web/src/features/import/ui/import-console-inspector.tsx';
import { initialPicks } from '/apps/web/src/features/import/domain/steps.ts';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
await loadCatalog('ko');
const dry = {
  run_id: 'run-1', input_rows: 2, candidate_rows: 2, preserved_rows: 0,
  insert_candidates: 2, update_candidates: 0, unchanged_rows: 0, excluded_rows: 0, unsettled_rows: 0,
  companies: [], org_unit_bound_rows: 2, org_unit_unbound_rows: 0, unresolved_org_units: [],
  dry_run_digest: 'a'.repeat(64), decisions: {}, remembered: [], auto_mapped: [{ value: 'Full-time', code: 'REGULAR', rows: 2 }],
  employment_type_empty_rows: 0, unplaced: { rows: 0, by_reason: {} }, phone_unstored_rows: 0,
  review: { count: 0, blocking: 0, items: [], groups: [] },
  rows: [{ source_key: 'S1:2', sheet: 'S1', row: 2, name: 'RowA', outcome: 'insert' }, { source_key: 'S1:3', sheet: 'S1', row: 3, name: 'RowB', outcome: 'insert' }],
};
const noop = () => undefined;
const shell = (p) => createElement('div', null, p.body, createElement(ImportConsoleInspector, {
  dry, picks: initialPicks(), currentItem: p.currentItem, activeRow: p.activeRow, sexMapped: p.sexMapped, busy: p.resolveBusy,
  onResolve: p.onResolve, onSheets: p.onSheets, onDryRun: p.onDryRun, onExpired: p.onExpired,
}));
createRoot(document.getElementById('root')).render(
  createElement(QueryClientProvider, { client: new QueryClient({ defaultOptions: { queries: { retry: false } } }) },
    createElement(DryRunStep, { picks: initialPicks(), onPicks: noop, dry, onDryRun: noop, onApplied: noop, onJob: noop, onExpired: noop, onSheets: noop, onRestart: noop, consoleShell: shell })),
);
`;

let server: ViteDevServer;
let browser: Browser;
let page: Page;

beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({
    configFile: false,
    cacheDir: ".cache/dryrun-console-values-test",
    logLevel: "error",
    define: { "process.env.VIRT_ON": "true" },
    optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{
      name: "dryrun-console-values-plugin",
      resolveId: (id) => (id === "/harness.js" ? "\0harness" : undefined),
      load: (id) => (id === "\0harness" ? HARNESS_CODE : undefined),
      configureServer: (vite) => {
        vite.middlewares.use((req, res, next) => {
          if (req.url !== "/") return next();
          res.setHeader("Content-Type", "text/html");
          res.end('<!doctype html><html lang="ko" data-experience="console"><head><title>Dry run</title></head><body><div id="root"></div><script type="module" src="/harness.js"></script></body></html>');
        });
      },
    }],
  });
  await server.listen();
  browser = await browserEngine().launch();
  page = await browser.newPage();
}, 60_000);

afterAll(async () => {
  await browser?.close();
  await server?.close();
});

test("choosing a catalog-matched value opens its answer in the Console inspector", async () => {
  const values = page.getByRole("grid", { name: t("importValues.title", { kind: t("import.decision.employment_type_map") }) });
  await openBrowserTestPage(page, server.resolvedUrls!.local[0]!, values);
  const inspector = page.locator("section").filter({ has: page.locator("#import-inspector") });
  await expect(inspector.locator("#import-resolve")).toHaveCount(0);
  await values.getByRole("row").filter({ hasText: "Full-time" }).click();
  await expect(inspector.locator("section[aria-labelledby='import-resolve']")).toContainText("Full-time");
}, 60_000);
