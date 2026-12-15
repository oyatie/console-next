// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { resolve } from "node:path";
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { createServer, type ViteDevServer } from "vite";
import { browserEngine, browserTestOptimizeDeps, openBrowserTestPage, type Browser, type Page } from "../../../lib/browser-test";

// In the Console look the dry run's cards follow its result card in the page's flow: scrolled to a value table below a
// department offered for creation, the table's header is drawn below the result card, never under it.
const HARNESS_CODE = `
import { createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { DryRunStep } from '/apps/web/src/features/import/ui/dryrun-step.tsx';
import { DryRunBody } from '/apps/web/src/features/import/ui/import-console.tsx';
import { initialPicks } from '/apps/web/src/features/import/domain/steps.ts';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
await loadCatalog('ko');
const rows = Array.from({ length: 30 }, (_, i) => ({ source_key: 'S1:' + (i + 2), sheet: 'S1', row: i + 2, name: 'Row' + i, outcome: 'insert' }));
const offered = {
  id: 'unit_map#Synthetic Team@site', reason: 'unit_to_create', blocking: false, sheet: 'S1', row: 2, field: 'org_unit', value: 'Synthetic Team', rows: 1,
  workplace_id: 'site', resolution: { decision: 'unit_map', key: 'Synthetic Team', choices: [] },
};
const dry = {
  run_id: 'run-1', input_rows: 30, candidate_rows: 30, preserved_rows: 0,
  insert_candidates: 30, update_candidates: 0, unchanged_rows: 0, excluded_rows: 0, unsettled_rows: 0,
  companies: [], org_unit_bound_rows: 29, org_unit_unbound_rows: 1, unresolved_org_units: [],
  dry_run_digest: 'a'.repeat(64), decisions: {}, remembered: [], auto_mapped: [{ value: 'Full-time', code: 'REGULAR', rows: 30 }],
  employment_type_empty_rows: 0, unplaced: { rows: 0, by_reason: {} }, phone_unstored_rows: 0,
  review: { count: 1, blocking: 0, items: [offered], groups: [] },
  rows,
};
const noop = () => undefined;
const shell = (p) => createElement('main', { id: 'main', style: { height: '600px', overflow: 'auto' } }, createElement(DryRunBody, p));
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
    cacheDir: ".cache/dryrun-console-scroll-test",
    logLevel: "error",
    define: { "process.env.VIRT_ON": "true" },
    optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{
      name: "dryrun-console-scroll-plugin",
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

test("a value table scrolled to the top of the page is drawn below the result card, not under it", async () => {
  const values = page.getByRole("grid", { name: t("importValues.title", { kind: t("import.decision.employment_type_map") }) });
  await openBrowserTestPage(page, server.resolvedUrls!.local[0]!, values);
  const result = page.locator('section[aria-labelledby="import-dry"]');
  for (const scroll of ["start", "end"] as const) {
    await values.evaluate((el, block) => el.scrollIntoView({ block }), scroll);
    const header = (await values.getByRole("row").first().boundingBox())!;
    const card = (await result.boundingBox())!;
    expect(header.y, scroll).toBeGreaterThanOrEqual(card.y + card.height);
  }
}, 60_000);
