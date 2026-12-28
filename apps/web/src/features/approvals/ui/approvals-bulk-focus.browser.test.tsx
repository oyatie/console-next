// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { expect, type Browser, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { createServer, type ViteDevServer } from "vite";
import { afterAll, beforeAll, expect as same, test } from "vitest";
import { browserEngine, browserTestOptimizeDeps } from "../../../lib/browser-test";
import type { ApprovalItem } from "../api";

const item = (n: number): ApprovalItem => ({
  id: `approval-${n}`, box: "pending", title: `Change ${n}`, summary: "", document_no: `AP-${n}`, revision: 1,
  source: { key: "org_change", label: "Org change" }, status: { key: "waiting", label: "Waiting", tone: "warn" },
  requester: null, requested_at: "2026-11-03T01:00:00Z", due_at: null, facts: [], route: [], viewer: { kind: "org_change", id: `change-${n}` },
} as unknown as ApprovalItem);

const payRun = { ...item(3), id: "payroll_run:run-3", source: { key: "payroll", label: "Payroll" } } as ApprovalItem;

let server: ViteDevServer, browser: Browser, page: Page;
beforeAll(async () => {
  await loadCatalog("en");
  server = await createServer({
    configFile: false, cacheDir: ".cache/approvals-bulk-focus-test", logLevel: "error", optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), dirname(realpathSync("node_modules/pretendard"))] } },
    plugins: [{ name: "approvals-bulk-focus-test",
      resolveId: id => id === "/approvals-bulk-focus-test.js" ? "\0approvals-bulk-focus-test" : undefined,
      load: id => id === "\0approvals-bulk-focus-test" ? `
        import { createElement as h, useState } from 'react';
        import { createRoot } from 'react-dom/client';
        import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
        import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from '@tanstack/react-router';
        import { i18n, loadCatalog } from '@console/i18n';
        import { ConsoleApprovalsTable } from '/apps/web/src/features/approvals/ui/approvals-console.tsx';
        import '/apps/web/src/app.css';
        await loadCatalog('en'); i18n.set('en');
        // With payrun, a payroll run is listed too, and a row leaves the list as its approval is answered.
        const payrun = new URL(location.href).searchParams.has('payrun');
        const start = payrun ? ${JSON.stringify([item(1), payRun])} : new URL(location.href).searchParams.has('many') ? ${JSON.stringify(Array.from({ length: 60 }, (_, i) => item(i + 1)))} : ${JSON.stringify([item(1), item(2)])};
        // With settle, the inbox reads its list again after an approval and the approved rows leave it.
        const settle = new URL(location.href).searchParams.has('settle');
        function Demo() {
          const [items, setItems] = useState(start);
          const [checked, setChecked] = useState([]);
          const [pending, setPending] = useState(false);
          const [notice, setNotice] = useState();
          // Somebody else answers the ticked papers.
          window.elsewhere = () => { setChecked([]); setNotice(h('span', null, 'Changed elsewhere')); };
          // A bulk approval answers after a moment and clears the selection, as the inbox does.
          const approve = () => { setPending(true); setTimeout(() => {
            setPending(false); setChecked([]);
            if (payrun) setItems(left => left.filter(i => !checked.includes(i.id)));
            if (settle) setTimeout(() => setItems(left => left.filter(i => !checked.includes(i.id))), 100);
          }, 200); };
          window.ticked = checked;
          return h('div', null, h('input', { id: 'find', 'aria-label': 'Find' }), h(ConsoleApprovalsTable, { items, onSelect: () => {}, emptyTitle: 'None', selectable: true, checkedIds: checked, notice,
            onToggleCheck: (id, on) => setChecked(c => on ? [...c, id] : c.filter(x => x !== id)),
            onToggleAll: on => setChecked(on ? items.map(i => i.id) : []),
            onBulkApprove: approve, onClearSelection: () => setChecked([]), bulkPending: pending,
            emptiedFocus: () => document.getElementById('find') }));
        }
        const root = createRootRoute();
        const list = createRoute({ getParentRoute: () => root, path: '/', component: Demo });
        const detail = createRoute({ getParentRoute: () => root, path: '/approvals/$approvalId', component: () => null });
        const router = createRouter({ routeTree: root.addChildren([list, detail]), history: createMemoryHistory({ initialEntries: ['/'] }) });
        await router.load();
        createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() }, h(RouterProvider, { router })));
      ` : undefined,
      configureServer: vite => { vite.middlewares.use((req, res, next) => {
        if (req.url?.split("?")[0] !== "/approvals-bulk-focus-test") return next();
        res.setHeader("Content-Type", "text/html");
        res.end('<html lang="en"><title>Approvals</title><main class="main"><div class="page" id="root"></div></main><script type="module" src="/approvals-bulk-focus-test.js"></script></html>');
      }); },
    }],
  });
  await server.listen();
  browser = await browserEngine().launch();
  page = await browser.newPage();
  await page.setViewportSize({ width: 1440, height: 900 });
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

test("when the bulk bar goes away under the keyboard, focus lands on select all", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}approvals-bulk-focus-test`);
  const all = page.getByRole("checkbox", { name: t("approvals.select.all"), exact: true });
  const first = page.getByRole("checkbox", { name: t("approvals.select.row", { title: "Change 1" }), exact: true });
  const clear = page.getByRole("button", { name: t("approvals.bulk.clear"), exact: true });
  const approve = page.getByRole("button", { name: t("approvals.bulk.approve"), exact: true });
  // Clearing the selection.
  await first.focus();
  await page.keyboard.press("Space");
  await clear.focus();
  await page.keyboard.press("Enter");
  await expect(clear).toHaveCount(0);
  await expect(all).toBeFocused();
  // An approval that answers and clears the selection.
  await first.focus();
  await page.keyboard.press("Space");
  await approve.focus();
  await page.keyboard.press("Enter");
  await expect(approve).toHaveCount(0);
  await expect(all).toBeFocused();
  // Unchecking the last row keeps focus where it is.
  await first.focus();
  await page.keyboard.press("Space");
  await page.keyboard.press("Space");
  await expect(clear).toHaveCount(0);
  await expect(first).toBeFocused();
});

test("when the ticked paper changes elsewhere, the bar says so and nothing else, and focus lands on select all", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}approvals-bulk-focus-test`);
  await page.getByRole("checkbox", { name: t("approvals.select.row", { title: "Change 1" }), exact: true }).press("Space");
  await page.getByRole("button", { name: t("approvals.bulk.approve"), exact: true }).focus();
  await page.evaluate(() => (window as unknown as { elsewhere: () => void }).elsewhere());
  await expect(page.getByText("Changed elsewhere", { exact: true })).toBeVisible();
  await expect(page.getByText(t("approvals.bulk.selected", { count: 0 }), { exact: true })).toHaveCount(0);
  await expect(page.getByRole("checkbox", { name: t("approvals.select.all"), exact: true })).toBeFocused();
});

test("when an approval empties the list, focus lands on the search box", { timeout: 30_000 }, async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}approvals-bulk-focus-test?settle=1`);
  const all = page.getByRole("checkbox", { name: t("approvals.select.all"), exact: true });
  const first = page.getByRole("checkbox", { name: t("approvals.select.row", { title: "Change 1" }), exact: true });
  const approve = page.getByRole("button", { name: t("approvals.bulk.approve"), exact: true });
  // Rows are left: focus stays on select all.
  await first.focus();
  await page.keyboard.press("Space");
  await approve.focus();
  await page.keyboard.press("Enter");
  await expect(first).toHaveCount(0);
  await expect(all).toBeFocused();
  // The last row goes: select all goes with it, and focus moves to the search box.
  await page.keyboard.press("Space");
  await approve.focus();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { name: "None", exact: true })).toBeVisible();
  await expect(page.getByRole("textbox", { name: "Find", exact: true })).toBeFocused();
});

test("a payroll run has no box, and once only runs are left there is no box at all and focus lands on the first of them", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}approvals-bulk-focus-test?payrun=1`);
  const boxes = page.getByRole("checkbox");
  await page.getByRole("checkbox", { name: t("approvals.select.row", { title: "Change 1" }), exact: true }).focus();
  await expect(boxes).toHaveCount(2);
  await page.keyboard.press("Space");
  await expect(page.getByText(t("approvals.bulk.selected", { count: 1 }), { exact: true })).toBeVisible();
  await page.getByRole("button", { name: t("approvals.bulk.approve"), exact: true }).focus();
  await page.keyboard.press("Enter");
  await expect(boxes).toHaveCount(0);
  await expect(page.locator('[data-id="payroll_run:run-3"]')).toBeFocused();
});

// Sixty papers waiting: a page of its own that scrolls, so the bar for the ticked ones is needed far below the head.
const paper = (n: number) => page.getByRole("checkbox", { name: t("approvals.select.row", { title: `Change ${n}` }), exact: true });
const places = () => page.locator("[data-id]").evaluateAll(rows => rows.map(row => Math.round(row.getBoundingClientRect().top)));
const ticked = () => page.evaluate(() => (window as unknown as { ticked: string[] }).ticked);
const approveBar = () => page.getByRole("button", { name: t("approvals.bulk.approve"), exact: true });

for (const end of [false, true]) test(`pressing the same spot again takes the tick off the same paper${end ? " at the end of the list" : ""}`, async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}approvals-bulk-focus-test?many=1`);
  const n = end ? 59 : 3;
  await expect(paper(n)).toHaveCount(1);
  if (end) await page.locator("[data-id]").last().evaluate(row => {
    for (let box: Element | null = row; box; box = box.parentElement) box.scrollTop = box.scrollHeight;
  });
  const { x, y, width, height } = (await paper(n).boundingBox())!, before = await places();
  const press = () => page.mouse.click(x + width / 2, y + height / 2);
  await press();
  await expect(approveBar()).toBeInViewport({ ratio: 1 });
  same(await places()).toEqual(before);
  same(await ticked()).toEqual([`approval-${n}`]);
  await press();
  await expect(approveBar()).toHaveCount(0);
  same(await ticked()).toEqual([]);
  same(await places()).toEqual(before);
});

test("the lowest paper in view keeps its tick and its focus in view as it is ticked", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}approvals-bulk-focus-test?many=1`);
  await expect(paper(60)).toHaveCount(1);
  const n = await page.locator("[data-id]").evaluateAll(rows => rows.filter(row => row.getBoundingClientRect().bottom <= innerHeight).length);
  same(n).toBeLessThan(59);
  // With the keyboard: Safari gives a pressed box no focus.
  await paper(n).press("Space");
  await expect(approveBar()).toBeInViewport({ ratio: 1 });
  same(await ticked()).toEqual([`approval-${n}`]);
  const covered = await paper(n).evaluate(box => box.closest("[data-id]")!.getBoundingClientRect().bottom - document.querySelector("[data-sticky]")!.getBoundingClientRect().top);
  same(Math.round(covered)).toBeLessThanOrEqual(0);
  await expect(paper(n)).toBeFocused();
});

test("a box or a link reached with the keyboard comes out above the bar", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}approvals-bulk-focus-test?many=1`);
  await paper(1).press("Space");
  await expect(approveBar()).toBeInViewport({ ratio: 1 });
  const under = () => page.evaluate(() => document.activeElement!.getBoundingClientRect().bottom - document.querySelector("[data-sticky]")!.getBoundingClientRect().top);
  const link = (n: number) => page.locator(`[data-id="approval-${n}"]`).getByRole("link").last();
  // The first one that lies behind the bar, and those after it.
  const n = await page.locator("[data-id]").evaluateAll(rows => rows.filter(row => row.getBoundingClientRect().bottom <= document.querySelector("[data-sticky]")!.getBoundingClientRect().top).length) + 1;
  for (const target of [paper(n), link(n), paper(n + 1), link(n + 2)]) {
    await target.focus();
    await expect(target).toBeFocused();
    same(Math.round(await under())).toBeLessThanOrEqual(0);
  }
});
