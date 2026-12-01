// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { resolve } from "node:path";
import { type Browser, type Page } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { afterAll, beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { browserEngine, browserTestOptimizeDeps, openBrowserTestPage } from "../../../lib/browser-test";
import { refusalText } from "../../../reference/crud/present";

let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({
    configFile: false, cacheDir: ".cache/record-aside-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps, resolve: { dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{
      name: "record-aside-test",
      resolveId: id => id === "/aside-test.tsx" ? "\0aside-test.tsx" : undefined,
      load: id => id === "\0aside-test.tsx" ? `
        import React from 'react';
        import { createRoot } from 'react-dom/client';
        import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
        import { createRootRoute, createRoute, createRouter, RouterProvider } from '@tanstack/react-router';
        import { loadCatalog } from '@console/i18n';
        import '/apps/web/src/app.css';
        import { EntityRecord } from '/apps/web/src/features/entity/ui/entity-record.tsx';
        import { entityQuery, entityEndQuery, entityHistoryQuery, entityDocumentsQuery, registrationChecksQuery } from '/apps/web/src/features/entity/api.ts';
        import { checklistRef } from '/apps/web/src/reference/entity/api.ts';
        import { myAccessQuery } from '/apps/web/src/reference/authz/api.ts';
        await loadCatalog('ko');
        document.documentElement.dataset.experience = 'console';
        // As the app's defaults: a failed read is asked again only by a person's retry.
        const client = new QueryClient({ defaultOptions: { queries: { enabled: false, retry: false, retryOnMount: false } } });
        const seed = (q, data) => client.fetchQuery({ ...q, queryFn: async () => data });
        await seed(entityQuery('entity'), {
          id: 'entity', biz_kind: 'CORPORATION', can_manage: true,
          current: { name: 'Nuri Co', representatives: ['Kim Rep'], directors: [] },
          registrations: [{ id: 'reg-1', closed_on: null, brn: { value: '1234567890', display: '123-45-67890' }, current: { opened_on: '2020-01-01', business_types: [] }, verification: { status: 'UNVERIFIED' } }],
          workplaces: [], scheduled: [], identity_problems: [], name_reviews: [],
          regular_workers: { value: null, status: 'HOLD', live_headcount: 0, missing: [], basis: 'LSA_DECREE_7_2' },
        });
        await seed(checklistRef, { phase: 'OPERATING' });
        await seed(entityEndQuery('entity'), { delete: { allowed: false, refusal: null } });
        await seed(entityHistoryQuery('entity'), { items: [] });
        await seed(entityDocumentsQuery('entity'), { items: [] });
        await seed(registrationChecksQuery('reg-1'), { items: [], latest_status: null, latest_validate: null, availability: { available: true, reason: null } });
        window.__answerAccess = () => seed(myAccessQuery, { phase: 'OPERATING', is_ops: false, entries: [] });
        // 'late': a record whose side reads and access are still on the wire when it is drawn, each answering when the
        // test says. 'idle': one whose documents and end reads are never asked (as offline), whose history failed and whose
        // check failed once and waits out its retry. 'down': one whose kept original is listed and whose access read failed.
        const id = location.pathname.split('/').pop();
        const doc = { id: 'doc-1', kind: 'OTHER', file_name: 'cert.pdf', content_type: 'application/pdf', byte_size: 100, uploaded_at: '2026-01-01T00:00:00Z', retention_key: 'retention.entity_registration_document', extraction_status: 'NONE' };
        if (id !== 'entity') {
          await seed(entityQuery(id), {
            id, biz_kind: 'CORPORATION', can_manage: true,
            current: { name: { late: 'Late Co', idle: 'Idle Co', down: 'Down Co' }[id], representatives: ['Kim Rep'], directors: [] },
            registrations: [{ id: 'reg-' + id, closed_on: null, brn: { value: '1234567890', display: '123-45-67890' }, current: { opened_on: '2020-01-01', status: 'CONTINUING', business_types: [] }, verification: { status: 'UNVERIFIED' } }],
            workplaces: [], scheduled: [], identity_problems: [], name_reviews: [],
            regular_workers: { value: null, status: 'HOLD', live_headcount: 0, missing: [], basis: 'LSA_DECREE_7_2' },
          });
        }
        const unchecked = { items: [], latest_status: null, latest_validate: null, availability: { available: false, reason: 'NOT_CONFIGURED' } };
        if (id === 'idle') {
          await window.__answerAccess();
          const down = async () => { throw new Error('unavailable'); };
          await client.fetchQuery({ ...entityHistoryQuery('idle'), queryFn: down }).catch(() => {});
          void client.fetchQuery({ ...registrationChecksQuery('reg-idle'), retry: 1, retryDelay: 600_000, queryFn: down }).catch(() => {});
        }
        if (id === 'down') {
          await seed(entityDocumentsQuery('down'), { items: [doc] });
          await client.fetchQuery({ ...myAccessQuery, queryFn: async () => { throw new Error('unavailable'); } }).catch(() => {});
        }
        if (id === 'late') {
          window.answerRead = {};
          const inFlight = (name, q, data) => {
            const answer = Promise.withResolvers();
            window.answerRead[name] = () => answer.resolve(data);
            void client.fetchQuery({ ...q, queryFn: () => answer.promise });
          };
          inFlight('access', myAccessQuery, { phase: 'OPERATING', is_ops: false, entries: [] });
          inFlight('documents', entityDocumentsQuery('late'), { items: [doc] });
          inFlight('history', entityHistoryQuery('late'), { items: [1, 2].map(version => ({ version, effective_from: '2026-01-01', recorded_at: '2026-01-01T00:00:00Z', change_mode: 'SETUP', changes: [], actor_name: 'Kim' })) });
          inFlight('checks', registrationChecksQuery('reg-late'), unchecked);
          inFlight('end', entityEndQuery('late'), { delete: { allowed: false, refusal: 'record_has_history' } });
        }
        const root = createRootRoute();
        const app = createRoute({ getParentRoute: () => root, id: 'app' });
        const detail = createRoute({ getParentRoute: () => app, path: '/org/entities/$id', component: () => React.createElement(EntityRecord, { id }) });
        const router = createRouter({ routeTree: root.addChildren([app.addChildren([detail])]) });
        createRoot(document.getElementById('root')).render(React.createElement(QueryClientProvider, { client }, React.createElement(RouterProvider, { router })));
      ` : undefined,
    }],
  });
  await server.listen();
  browser = await browserEngine().launch();
  page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  await page.route(url => !url.pathname.includes(".") && !url.pathname.startsWith("/@"), route => route.fulfill({
    contentType: "text/html", body: '<html lang="ko"><div id="root"></div><script type="module" src="/aside-test.tsx"></script></html>',
  }));
  // The seeded reads stay as seeded: a refetch never answers.
  await page.route(url => url.pathname.startsWith("/api/"), () => {});
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}org/entities/entity`, page.getByRole("heading", { name: "Nuri Co", level: 1 }));
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

// The record locks itself while the reader's phase is unknown: drawn without its verbs then, the aside's registration
// check and close cards grew when the access read answered and moved everything below them (9 px).
test("an access read answering after the record is drawn moves nothing in its aside", async () => {
  const aside = page.locator("aside");
  const parts = aside.locator(":scope > *");
  await parts.first().waitFor();
  await page.evaluate(() => document.fonts.ready.then(() => undefined));
  const boxes = () => parts.evaluateAll(els => els.map(el => el.getBoundingClientRect().toJSON()));
  const before = await boxes();
  // While the phase is unknown the verbs are in place but cannot be pressed or reached.
  expect(await aside.getByRole("button").evaluateAll(els => els.map(el => el.textContent))).toEqual([]);
  expect(await aside.locator("button").count()).toBeGreaterThan(0);
  await page.evaluate(() => (window as unknown as { __answerAccess: () => Promise<unknown> }).__answerAccess());
  await page.getByRole("button", { name: t("nts.action.status"), exact: true }).waitFor();
  expect(await boxes()).toEqual(before);
});

const openRecord = async (id: string, name: string) => {
  const opened = await browser.newPage({ viewport: { width: 1280, height: 720 } });
  await opened.route(url => !url.pathname.includes(".") && !url.pathname.startsWith("/@"), route => route.fulfill({
    contentType: "text/html", body: '<html lang="ko"><div id="root"></div><script type="module" src="/aside-test.tsx"></script></html>',
  }));
  await opened.route(url => url.pathname.startsWith("/api/"), () => {});
  await openBrowserTestPage(opened, `${server.resolvedUrls!.local[0]}org/entities/${id}`, opened.getByRole("heading", { name, level: 1 }));
  return opened;
};

// Each order answers a different side read last, and the documents before or after the access read.
const ORDERS = [
  ["access", "documents", "history", "end", "checks"],
  ["documents", "access", "checks", "end", "history"],
  ["access", "documents", "checks", "history", "end"],
];
// Every case has its own page, opened here with its reads still in flight; each case answers them.
const latePages = new Map<string, Page>();
let idle: Page;
let down: Page;
beforeAll(async () => {
  for (const order of ORDERS) latePages.set(order.join(), await openRecord("late", "Late Co"));
  idle = await openRecord("idle", "Idle Co");
  down = await openRecord("down", "Down Co");
}, 60_000);

// Drawn before its side reads answered, the record moved under the pointer as each landed: the documents read put the
// original's verb beside the certificate's suspend verb (101 px), and the access read the other verbs around it; the
// check card's loading block (144 px), the history's loading line and the close card's guess gave way to answers of
// other heights, moving the side column's cards below them.
test.each(ORDERS)("side reads answering after the record is drawn move nothing already on screen (%s, %s, %s, %s, %s)", async (...order) => {
  const late = latePages.get(order.join())!;
  try {
    // Where everything on screen is now; then, after each answer, what of it is still on screen but elsewhere.
    const shown = () => late.evaluate(() => {
      const boxes = new Map<Element, { x: number; y: number }>();
      for (const el of document.querySelectorAll("#root *")) {
        const r = el.getBoundingClientRect();
        if (r.width * r.height > 0 && el.checkVisibility({ visibilityProperty: true })) boxes.set(el, { x: Math.round(r.x), y: Math.round(r.y) });
      }
      (window as unknown as { shownBoxes: typeof boxes }).shownBoxes = boxes;
    });
    const moved = () => late.evaluate(() => [...(window as unknown as { shownBoxes: Map<Element, { x: number; y: number }> }).shownBoxes].flatMap(([el, was]) => {
      const r = el.getBoundingClientRect();
      const now = { x: Math.round(r.x), y: Math.round(r.y) };
      return el.isConnected && el.checkVisibility({ visibilityProperty: true }) && (now.x !== was.x || now.y !== was.y)
        ? [`${el.tagName.toLowerCase()} 「${(el.getAttribute("aria-label") ?? el.textContent ?? "").trim().slice(0, 30)}」 ${was.x},${was.y} → ${now.x},${now.y}`] : [];
    }));
    const frames = () => late.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
    await shown();
    for (const read of order) {
      await late.evaluate(name => (window as unknown as { answerRead: Record<string, () => void> }).answerRead[name]!(), read);
      await frames();
      expect.soft(await moved(), `${read} answered`).toEqual([]);
      await shown();
    }
    // Every answer is drawn: the head's verbs, the history's entries, the check card's answer, the close card's refusal.
    await late.getByRole("button", { name: t("entityRecord.cert.original"), exact: true }).waitFor();
    await late.getByRole("button", { name: t("entityOps.suspend.of", { name: "123-45-67890" }), exact: true }).waitFor();
    await late.getByRole("region", { name: t("entityRecord.history.title"), exact: true }).getByRole("listitem").first().waitFor();
    await late.getByText(t("nts.unavailable.NOT_CONFIGURED")).waitFor();
    await late.getByText(refusalText("record_has_history")!).waitFor();
    expect(await moved()).toEqual([]);
  } finally { await late.close(); }
});

test("side reads not on the wire or failed hold nothing back, and a retry keeps the column drawn", async () => {
  try {
    const close = idle.getByRole("heading", { name: t("entityRecord.close.title"), exact: true });
    await idle.getByRole("button", { name: t("entityOps.suspend.of", { name: "123-45-67890" }), exact: true }).waitFor();
    await close.waitFor();
    // The failed history is asked again: its section waits on the answer, the column around it stays.
    const retry = idle.getByRole("button", { name: t("common.retry"), exact: true });
    await retry.click();
    await retry.waitFor({ state: "detached" });
    await idle.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
    expect(await close.isVisible()).toBe(true);
  } finally { await idle.close(); }
});

// The reader's phase never comes when the access read fails: the head's verbs waited on it, and the kept original's
// verb, a read that needs no phase, was gone with the edit verbs.
test("a failed access read leaves the certificate's original in reach and offers no edit verb", async () => {
  try {
    await down.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
    expect(await down.getByRole("button", { name: t("entityRecord.cert.original"), exact: true }).isVisible()).toBe(true);
    expect(await down.getByRole("button", { name: t("entityOps.suspend.of", { name: "123-45-67890" }), exact: true }).count()).toBe(0);
  } finally { await down.close(); }
});
