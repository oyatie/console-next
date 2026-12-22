// SPDX-License-Identifier: LicenseRef-Proprietary
import { resolve } from "node:path";
import { realpathSync } from "node:fs";
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as dom } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { loadCatalog, t } from "@console/i18n";
import { browserEngine, browserTestOptimizeDeps, openBrowserTestPage, type Browser, type Page } from "../browser-test";

let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({
    configFile: false, cacheDir: ".cache/held-list-test", logLevel: "error",
    define: { "process.env.VIRT_ON": "true" }, optimizeDeps: browserTestOptimizeDeps, resolve: { dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{ name: "held-list-test",
      configureServer(vite) {
        vite.middlewares.use((req, res, next) => {
          if (!req.url?.startsWith("/held-list-test?")) return next();
          res.setHeader("Content-Type", "text/html");
          res.end('<!doctype html><html lang="ko"><title>Held</title><div id="root"></div><script type="module" src="/held-list-test.js"></script></html>');
        });
      },
      resolveId: id => id === "/held-list-test.js" ? "\\0held-list-test" : undefined,
      // A people list of 120 read 40 at a time, wired as the roster wires it: picked people hold the rows (useHeldList),
      // window.readAhead() reads the next page unasked, as the idle read ahead does, and window.reads counts the reads.
      load: id => id === "\\0held-list-test" ? `
        import React from 'react';
        import { createRoot } from 'react-dom/client';
        import { QueryClient, QueryClientProvider, useInfiniteQuery } from '@tanstack/react-query';
        import { loadCatalog } from '@console/i18n';
        import { LongTable } from '/apps/web/src/ui/long-table/long-table.tsx';
        import { NO_SELECTION } from '/apps/web/src/ui/long-table/selection.ts';
        import { useHeldList } from '/apps/web/src/lib/react/held-list.ts';
        import { cursorRead } from '/apps/web/src/lib/query.ts';
        import '/apps/web/src/app.css';
        await loadCatalog('ko');
        const h = React.createElement;
        window.reads = 0;
        const people = Array.from({ length: 120 }, (_, i) => ({ id: 'p' + i, name: 'Person ' + i }));
        const restored = new URLSearchParams(location.search).get('pick');
        function List() {
          const list = useInfiniteQuery(cursorRead('/people', {}, async cursor => {
            window.reads++;
            await new Promise(done => setTimeout(done, 50));
            const from = Number(cursor ?? 0);
            return { items: people.slice(from, from + 40), next_cursor: from + 40 < 120 ? String(from + 40) : null };
          }));
          const [sel, setSel] = React.useState(restored ? { kind: 'ids', ids: new Set([restored]) } : NO_SELECTION);
          const rows = React.useMemo(() => (list.data?.pages ?? []).flatMap(p => p.items), [list.data]);
          const picking = sel.kind === 'all' || sel.ids.size > 0;
          // For the race, deliver the prefetched page to the list in the first render with a selection.
          const held = useHeldList(list, window.landOnPick && !picking ? rows.slice(0, 40) : rows, picking);
          // Capture the first committed page before the table can request more to fill an empty viewport.
          React.useLayoutEffect(() => {
            if (rows.length) window.firstShown ??= held.rows.length;
          }, [rows, held.rows]);
          window.readAhead = () => list.fetchNextPage();
          return h(LongTable, { label: 'People', rows: held.rows, rowId: r => r.id, total: 120, countUnit: 'person',
            columns: [{ id: 'name', header: 'Name', cell: r => r.name, rowHeader: true }],
            hasMore: held.hasMore, loadingMore: list.isFetchingNextPage, onLoadMore: held.loadMore, empty: null,
            selection: sel, onSelectionChange: setSel, selectionActions: null });
        }
        const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
        createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client }, h('div', { style: { height: '600px', display: 'flex', flexDirection: 'column' } }, h(List))));
      ` : undefined }],
  });
  await server.listen();
  browser = await browserEngine().launch();
  page = await browser.newPage({ viewport: { width: 1280, height: 720 } });
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

const open = (pick = "") => openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}held-list-test?run=${Math.random()}&pick=${pick}`, page.getByRole("rowheader", { name: "Person 0", exact: true }));
const reads = () => page.evaluate(() => (window as unknown as { reads: number }).reads);
const rowCount = () => page.getByRole("grid").getByRole("rowheader").count();
const lastRowIndex = () => page.getByRole("grid").getByRole("row").last().getAttribute("aria-rowindex");

test("a selection restored before the first page arrives shows the rows and keeps the person picked", async () => {
  await open("p0");
  expect(await page.evaluate(() => (window as unknown as { firstShown: number }).firstShown)).toBe(40);
  const row = (name: string) => page.getByRole("row").filter({ has: page.getByRole("rowheader", { name, exact: true }) });
  await dom(row("Person 0").getByRole("checkbox")).toBeChecked();
  await dom(row("Person 1").getByRole("checkbox")).not.toBeChecked();
  expect(await reads()).toBe(1);
});

test("with a person picked, reaching the end reads the next page once and shows it, unpicked", async () => {
  await open();
  await page.getByRole("grid").getByRole("row").nth(1).locator("label", { has: page.getByRole("checkbox") }).click();
  const before = await reads();
  await page.getByRole("grid").evaluate(el => { el.scrollTop = el.scrollHeight; });
  await dom(page.getByRole("rowheader", { name: "Person 40", exact: true })).toBeVisible();
  expect(await reads()).toBe(before + 1);
  await dom(page.getByRole("row").filter({ has: page.getByRole("rowheader", { name: "Person 40", exact: true }) }).getByRole("checkbox")).not.toBeChecked();
  await dom(page.getByRole("status").filter({ hasText: t("uiLongTable.selection.ids", { count: 1, unit: "person" }) })).toBeVisible();
  // Nothing more is read while the end of the new page stays out of reach.
  await page.waitForTimeout(500);
  expect(await reads()).toBe(before + 1);
});

test("a page landing in the same render as a header pick does not take away the whole-filter offer", async () => {
  await open();
  await page.evaluate(async () => {
    const list = window as unknown as { landOnPick: boolean; readAhead: () => Promise<unknown> };
    list.landOnPick = true;
    await list.readAhead();
  });
  await page.getByRole("grid").getByRole("row").first().locator("label", { has: page.getByRole("checkbox") }).click();
  await dom(page.getByRole("status").filter({ hasText: t("uiLongTable.selection.ids", { count: 40, unit: "person" }) })).toBeVisible();
  await dom(page.getByRole("button", { name: t("uiLongTable.selection.selectAll", { total: 120, unit: "person" }) })).toBeVisible();
  const before = await reads();
  await page.getByRole("grid").evaluate(el => { el.scrollTop = el.scrollHeight; });
  await dom(page.getByRole("rowheader", { name: "Person 40", exact: true })).toBeVisible();
  expect(await reads()).toBe(before);
});

test("with every shown row picked, a page read ahead unasked waits, so the offer of the whole filter stays", async () => {
  await open();
  await page.getByRole("grid").getByRole("row").first().locator("label", { has: page.getByRole("checkbox") }).click();
  const offer = page.getByRole("button", { name: t("uiLongTable.selection.selectAll", { total: 120, unit: "person" }) });
  await dom(offer).toBeVisible();
  const shown = await lastRowIndex();
  await page.evaluate(() => (window as unknown as { readAhead: () => Promise<unknown> }).readAhead());
  await page.waitForTimeout(300);
  expect(await lastRowIndex()).toBe(shown);
  await dom(offer).toBeVisible();
  // Reaching the end then shows the held page without another read.
  const before = await reads();
  await page.getByRole("grid").evaluate(el => { el.scrollTop = el.scrollHeight; });
  await dom(page.getByRole("rowheader", { name: "Person 40", exact: true })).toBeVisible();
  expect(await reads()).toBe(before);
  expect(await rowCount()).toBeGreaterThan(0);
});
