// SPDX-License-Identifier: LicenseRef-Proprietary
import { dirname, resolve } from "node:path";
import { realpathSync } from "node:fs";
import { AxeBuilder } from "@axe-core/playwright";
import { afterAll, beforeAll, expect, test } from "vitest";
import { createServer, searchForWorkspaceRoot, type ViteDevServer } from "vite";
import { loadCatalog, t } from "@console/i18n";
import { browserEngine, browserTestOptimizeDeps, type Browser, type Page } from "../browser-test";

// A refusal's standalone links (the changed record's history, the request's outcome) are targets of their own, not words
// in a sentence: in the Console look's 12 px text, two stacked one under the other sat 21 px apart (WCAG 2.5.8).
let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({
    configFile: false, appType: "custom", cacheDir: ".cache/vite-command-error-test",
    optimizeDeps: browserTestOptimizeDeps,
    resolve: { alias: { "@console/api": resolve("packages/api/src"), "@console/i18n": resolve("packages/i18n/src") }, dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [searchForWorkspaceRoot(process.cwd()), dirname(realpathSync(resolve("node_modules/pretendard")))] } },
    plugins: [{
      name: "command-error-test",
      configureServer(s) {
        s.middlewares.use((req, res, next) => {
          if (req.url !== "/command-error-fixture") return next();
          res.setHeader("Content-Type", "text/html; charset=utf-8");
          res.end('<!doctype html><html lang="ko" data-experience="console"><head><title>Command error</title></head><body><div id="root"></div><script type="module" src="/__command-error-test.tsx"></script></body></html>');
        });
      },
      resolveId: id => id === "/__command-error-test.tsx" ? id : undefined,
      load: id => id === "/__command-error-test.tsx" ? `import "/apps/web/src/app.css";
      import React from "react";
      import { createRoot } from "react-dom/client";
      import { createRouter, createRootRoute, createRoute, RouterProvider, createMemoryHistory } from '@tanstack/react-router';
      import { ApiError } from '@console/api';
      import { loadCatalog } from '@console/i18n';
      import { CommandError } from '/apps/web/src/lib/react/command-error.tsx';
      await loadCatalog('ko');
      const h = React.createElement;
      const lastChange = { actor_name: 'Synthetic Editor', actor_kind: 'USER', recorded_at: '2026-10-09T05:06:00Z', fields: ['main_phone'], audit_id: 'audit-1', redacted: false };
      const stale = new ApiError(409, 'stale_revision', 'record changed', [], 'operation-1', true, [], { lastChange });
      const invalid = new ApiError(422, 'validation_failed', 'invalid', [], 'operation-2', true, [], { errors: [{ field: 'main_phone', code: 'invalid' }] });
      const root = createRootRoute({ component: () => h('main', null,
        h('section', { 'data-case': 'stale', style: { width: 560 } }, h(CommandError, { error: stale, historyHref: '/history', fieldLabel: () => 'Main phone' })),
        h('section', { 'data-case': 'invalid', style: { width: 560 } }, h(CommandError, { error: invalid, fieldLabel: () => 'Main phone' }))) });
      const routeTree = root.addChildren([createRoute({ getParentRoute: () => root, path: '/requests/$id' }), createRoute({ getParentRoute: () => root, path: '/history' })]);
      const router = createRouter({ routeTree, history: createMemoryHistory({ initialEntries: ['/'] }) });
      createRoot(document.getElementById('root')).render(h(RouterProvider, { router }));
` : undefined,
    }],
  });
  await server.listen();
  browser = await browserEngine().launch();
  page = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage();
  await page.goto(`${server.resolvedUrls!.local[0]}command-error-fixture`);
  await page.locator('[data-case="invalid"] [data-component="error-summary"]').waitFor();
  await page.evaluate(async () => { await document.fonts.ready; });
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

test.each(["light", "dark"])("a refusal's standalone links meet the 24 px target rule in the Console look (%s)", async (theme) => {
  await page.locator("html").evaluate((el, value) => { el.dataset.theme = value; }, theme);
  const { violations } = await new AxeBuilder({ page }).withRules(["target-size"]).analyze();
  expect(violations.flatMap(v => v.nodes.map(n => n.target.join(" ")))).toEqual([]);
  const links = page.getByRole("link", { name: t("requestOutcome.history"), exact: true }).or(page.getByRole("link", { name: t("requestOutcome.open"), exact: true }));
  await expect.poll(() => links.count()).toBe(3);
  for (const box of await Promise.all((await links.all()).map(link => link.boundingBox()))) expect(box!.height).toBeGreaterThanOrEqual(24);
});

// The refusal's reason disclosure stands on its own line among those links: its summary is a target of its own too, whatever
// a neighbour's spacing (axe only measured the spacing, which the fonts and the refusal's surroundings decide).
test("a refusal's reason disclosure keeps a 24 px target in the Console look", async () => {
  const summaries = page.getByText(t("common.denied.why"), { exact: true });
  await expect.poll(() => summaries.count()).toBe(2);
  for (const box of await Promise.all((await summaries.all()).map(summary => summary.boundingBox()))) expect(box!.height).toBeGreaterThanOrEqual(24);
});
