// SPDX-License-Identifier: LicenseRef-Proprietary
import { browserTestOptimizeDeps, dropRoutes } from "../../../lib/browser-test";
import { resolve } from "node:path";
import { realpathSync } from "node:fs";
import { loadCatalog, t } from "@console/i18n";
import { chromium, type Browser, type Page } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { afterAll, beforeAll, expect, test } from "vitest";
let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({ configFile: false, cacheDir: ".cache/trail-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{ name: "trail-test", resolveId: (id) => id === "/trail-test.js" ? "\0trail-test" : undefined,
      load: (id) => id === "\0trail-test" ? `
        import {createElement} from 'react'; import {createRoot} from 'react-dom/client'; import {flushSync} from 'react-dom';
        import {QueryClient,QueryClientProvider} from '@tanstack/react-query';
        import {createMemoryHistory,createRootRoute,createRouter,RouterContextProvider} from '@tanstack/react-router';
        import {loadCatalog} from '@console/i18n';
        import {CaseSheet,LifecycleTrail,TrailItems} from '/apps/web/src/features/people/ui/lifecycle-trail.tsx';
        import ExitBoardGallery from '/apps/web/src/features/people/ui/exit-board.gallery.tsx';
        import '/apps/web/src/app.css';
        await loadCatalog('ko');
        const root=createRoot(document.getElementById('root')),client=new QueryClient();
        window.showExitBoard=()=>flushSync(()=>root.render(createElement(ExitBoardGallery)));
        const router=createRouter({routeTree:createRootRoute(),history:createMemoryHistory({initialEntries:['/']})});
        window.showTrail=(cancelled)=>flushSync(()=>root.render(createElement(QueryClientProvider,{client},
          createElement(RouterContextProvider,{router},createElement(TrailItems,{onRecord:()=>{},value:{
            id:'case',employee_id:'person',kind:'EXIT',state:cancelled?'CANCELLED':'OPEN',effective_date:'2026-10-25',
            cancellation_reason:cancelled?'계약 연장 합의':null,items:[{id:'doc',kind:'DOC',label:'검증 서류',
            status:cancelled?'CANCELLED':'OPEN',basis:{},record_target:'contract',filing_obligation_id:'filing'}]}})))));
        window.showTrail(false);
        window.showEvidence=(recorded,name)=>flushSync(()=>root.render(createElement(QueryClientProvider,{client},
          createElement(RouterContextProvider,{router},createElement(TrailItems,{onRecord:()=>{},value:{
            id:'evidence-case',employee_id:'person',kind:'HIRE',state:'OPEN',effective_date:'2026-10-25',items:[
              {id:'evidence',kind:'DOC',label:'검증 서류',status:recorded?'DONE_ATTESTED':'OPEN',basis:{},owner_line:'hr.personal:manage',completion_rule_ref:'LIFECYCLE_ITEM_ATTESTED',
                observed_ref:recorded?{document:{name,url:'https://evidence.example/document.pdf'}}:null},
              {id:'next',kind:'REC',label:'후속 기록',status:'OPEN',basis:{},record_target:'birth_date'},
            ]}})))));
        window.showCase=behind=>flushSync(()=>root.render(createElement(QueryClientProvider,{client:new QueryClient(),key:Math.random()},
          createElement(RouterContextProvider,{router},behind&&createElement(LifecycleTrail,{employeeId:'person',exitCaseId:'held-case'}),createElement(CaseSheet,{id:'held-case',onClose:()=>{}})))));
      ` : undefined,
      configureServer: (vite) => { vite.middlewares.use((req, res, next) => {
        if (req.url !== "/trail-test") return next();
        res.setHeader("Content-Type", "text/html"); res.end('<div id="root"></div><script type="module" src="/trail-test.js"></script>');
      }); },
    }],
  });
  await server.listen(); browser = await chromium.launch(); page = await browser.newPage();
  await page.goto(`${server.resolvedUrls!.local[0]}trail-test`);
  await page.getByRole("button", { name: "검증 서류" }).waitFor();
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });
test("a live cancellation keeps the paperwork group in place and retains its rows and reason", async () => {
  const group = page.getByRole("region", { name: "서류 · 기록" });
  const before = (await group.boundingBox())!;
  await page.evaluate(() => (window as unknown as { showTrail: (cancelled: boolean) => void }).showTrail(true));
  const after = (await group.boundingBox())!;
  expect(after.height).toBeGreaterThanOrEqual(before.height);
  expect(after.y).toBe(before.y);
  expect(await group.textContent()).toContain("취소");
  expect(await page.getByText("계약 연장 합의").isVisible()).toBe(true);
  expect(await group.getByText("검증 서류", { exact: true }).count()).toBe(1);
});

test.each([1440, 390].flatMap((width) => ["서명한 입사 계약서", "서명한 입사 계약서 ".repeat(20)].map((name) => ({ width, name }))))("a document receipt shows a copyable URL below the name at $width px ($name)", async ({ width, name }) => {
  await page.setViewportSize({ width, height: 1000 });
  await page.evaluate((dark) => { document.documentElement.dataset.theme = dark ? "dark" : "light"; }, width === 390);
  const show = (recorded: boolean) => page.evaluate((value) => (window as unknown as { showEvidence: (recorded: boolean, name: string) => void }).showEvidence(value.recorded, value.name), { recorded, name });
  await show(false);
  await page.evaluate(() => document.fonts.ready.then(() => undefined));
  const next = page.locator("#item-next").getByRole("button");
  await show(true);
  await page.evaluate(() => document.fonts.ready.then(() => undefined));
  expect(await page.getByRole("link", { name, exact: true }).count()).toBe(0);
  const title = page.getByText(name, { exact: true });
  const url = page.getByText("https://evidence.example/document.pdf", { exact: true });
  expect(await title.isVisible()).toBe(true);
  expect(await url.isVisible()).toBe(true);
  expect(await page.getByRole("button", { name: "주소 복사", exact: true }).count()).toBe(1);
  const titleBox = (await title.boundingBox())!;
  const urlBox = (await url.boundingBox())!;
  expect(urlBox.y).toBeGreaterThanOrEqual(titleBox.y + titleBox.height);
  expect(await next.isVisible()).toBe(true);
  expect(await page.evaluate(() => document.scrollingElement!.scrollWidth <= innerWidth)).toBe(true);
});

test.each([1440, 1200, 390])("the exit board gallery arranges six accessible legs at %i px", async (width) => {
  await page.setViewportSize({ width, height: 1000 });
  await page.evaluate(() => (window as unknown as { showExitBoard: () => void }).showExitBoard());
  const board = page.getByRole("region", { name: "단계별 업무", exact: true });
  const legs = board.getByRole("region");
  expect(await legs.count()).toBe(6);
  expect(await page.getByRole("region", { name: "사건 일정" }).getByText("오늘", { exact: true }).isVisible()).toBe(true);
  const boxes = await Promise.all(Array.from({ length: 6 }, (_, i) => legs.nth(i).boundingBox()));
  expect(new Set(boxes.map(box => box!.y)).size).toBe(width === 1440 ? 1 : width === 1200 ? 2 : 6);
  expect(await page.evaluate(() => document.scrollingElement!.scrollWidth <= innerWidth)).toBe(true);
});

/** Records the one item of an open case, which is read again a second later, as from a server; `closed` counts the closings. With `behind` the page under the sheet shows the same case. */
async function recordItem(behind = false) {
  const asked = { recorded: false, closed: 0 };
  const value = () => ({ id: "held-case", employee_id: "person", kind: "CHANGE", state: asked.closed ? "CLOSED" : "OPEN", effective_date: "2026-10-25", version: 1, items: [{
    id: "paper", kind: "DOC", label: "Appointment paper", status: asked.recorded ? "DONE_ATTESTED" : "OPEN", basis: {}, version: 1, opens_in_days: null, completion_risk: "LOW",
    owner_line: "hr.personal:manage", completion_rule_ref: "LIFECYCLE_ITEM_ATTESTED",
    observed_ref: asked.recorded ? { document: { name: "Signed paper", url: "https://evidence.example/document.pdf" } } : null,
  }] });
  await dropRoutes(page);
  await page.route("**/api/v1/reason-codes?**", route => route.fulfill({ json: { items: [{ code: "REVIEW", system: false, label_ko: "Checked at work", active: true, requires_note: false }] } }));
  await page.route("**/api/v1/lifecycle-cases/held-case", async route => {
    if (asked.recorded) await new Promise(done => setTimeout(done, 1_000));
    await route.fulfill({ json: value() });
  });
  await page.route("**/api/v1/lifecycle-cases/held-case/items/paper/complete", route => { asked.recorded = true; return route.fulfill({ json: {} }); });
  await page.route("**/api/v1/lifecycle-cases/held-case/close", route => { asked.closed++; return route.fulfill({ json: {} }); });
  await page.setViewportSize({ width: 1440, height: 1000 });
  await page.evaluate(behind => (window as unknown as { showCase: (behind: boolean) => void }).showCase(behind), behind);
  await page.getByRole("dialog", { name: t("lifecycle.trail.title"), exact: true }).getByRole("button", { name: t("lifecycle.trail.attest"), exact: true }).click();
  const evidence = page.getByRole("dialog", { name: t("lifecycle.trail.attest"), exact: true });
  await evidence.getByLabel(t("lifecycle.trail.factDate")).fill("2026-10-25");
  await evidence.getByLabel(t("lifecycle.trail.documentName")).fill("Signed paper");
  await evidence.getByLabel(t("lifecycle.trail.documentUrl")).fill("https://evidence.example/document.pdf");
  await evidence.getByText("Checked at work", { exact: true }).click();
  await evidence.getByRole("button", { name: t("lifecycle.trail.attest"), exact: true }).click();
  await evidence.waitFor({ state: "hidden" });
  return asked;
}

test("a press on closing the case counts as soon as the dialog that recorded an item is gone", async () => {
  const asked = await recordItem();
  await page.getByRole("button", { name: t("lifecycle.trail.close"), exact: true }).hover();
  await page.mouse.down();
  await page.getByText("https://evidence.example/document.pdf", { exact: true }).waitFor();
  await page.mouse.up();
  await expect.poll(() => asked.closed).toBe(1);
});

test.each([false, true])("the keyboard stays on the item once it is recorded, though the button that opened the dialog is gone (same case on the page behind: %s)", async behind => {
  await recordItem(behind);
  await expect.poll(() => page.evaluate(() => document.activeElement!.closest('[role="dialog"]') && document.activeElement!.textContent)).toContain("Appointment paper");
  await page.keyboard.press("Tab");
  expect(await page.evaluate(() => document.activeElement!.getAttribute("aria-label"))).toBe(t("uiField.copyUrl"));
});
