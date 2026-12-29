// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { resolve } from "node:path";
import { expect as dom } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { afterAll, beforeAll, expect, test } from "vitest";
import { i18n, loadCatalog, t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { commitLabel } from "../../../ui/composer/actions";
import { screenAccess } from "../../../../../../e2e/mock/fixtures";
import { draft, minimumWageDraft } from "../../../../../../e2e/mock/employee-pay";
import type { Instrument } from "../present";
import { browserTestOptimizeDeps, chromium, type Browser, type Page } from "../../../lib/browser-test";

let server: ViteDevServer;
let browser: Browser;
let page: Page;
const errors: string[] = [];
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({ configFile: false, cacheDir: ".cache/employee-pay-browser-test", logLevel: "error", define: { "process.env.VIRT_ON": "true" }, optimizeDeps: browserTestOptimizeDeps,
    resolve: { dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{ name: "payroll-register-test", resolveId: id => id === "/payroll-test.js" ? "\0payroll-test" : undefined,
      load: id => id === "\0payroll-test" ? `
        import React from 'react'; import {createRoot} from 'react-dom/client';
        import {configure,session} from '@console/api';
        import {loadCatalog,i18n} from '@console/i18n';
        import {QueryClient,QueryClientProvider} from '@tanstack/react-query';
        import {createRouter,createRootRoute,createRoute,createMemoryHistory,RouterProvider,Outlet} from '@tanstack/react-router';
        import {EmployeePayLink} from '/apps/web/src/reference/payroll/ui/employee-pay-link.tsx';
        import {operationAccess} from '/apps/web/src/reference/authz/domain/operation-access.ts';
        import {ContractWageForm} from '/apps/web/src/features/payroll/ui/contract-wage-form.tsx';
        import {PayslipDraftView} from '/apps/web/src/features/payroll/ui/payslip-draft.tsx';
        import '/apps/web/src/app.css';
        configure({baseUrl:location.origin,refresh:{kind:'cookie'},passkeys:{get:async()=>null,create:async()=>null}});
        session.set({access_token:'local.'+btoa(JSON.stringify({sub:'payroll',org:'tenant',platform:false,roles:[],read_only:false}))+'.test',privacy_consent_accepted:true});
        await loadCatalog('ko');
        const draft=${JSON.stringify(draft)}; const root=createRoot(document.getElementById('root'));
        window.draw=(mode)=>root.render(React.createElement(PayslipDraftView,{data:{...draft,issuable:true,gross_won:mode==='unsafe'?Number.MAX_SAFE_INTEGER+1:draft.gross_won,minimum_wage_check:{...draft.minimum_wage_check,instrument:{...draft.minimum_wage_check.instrument,url:mode==='held'?'':draft.minimum_wage_check.instrument.url},hourly_floor_won:mode==='unsafe'?1.5:draft.minimum_wage_check.hourly_floor_won,passes:mode==='below'?false:mode==='incomparable'?null:true},blockers:[...draft.blockers,...(mode==='below'?['최저임금 미달: raw backend sentence']:[])],contract:mode==='no-source'?{...draft.contract,source_note:''}:draft.contract,deductions:draft.deductions.map(row=>({...row,blocked_by:mode==='blocked'?'unresolved':null,share_instrument:mode==='held'?{...row.instrument,url:''}:null,instrument:{...row.instrument,url:mode==='held'?'':row.instrument.url}}))}}));
        window.drawSources=(share)=>root.render(React.createElement(PayslipDraftView,{data:{...draft,deductions:[{...draft.deductions[0],share_instrument:share}]}}));
        window.drawMinimum=async(locale)=>{await loadCatalog(locale);i18n.set(locale);root.render(React.createElement(PayslipDraftView,{data:${JSON.stringify(minimumWageDraft(2027))}}));};
        window.drawLink=async(allowed,ready)=>{
          const client=new QueryClient({defaultOptions:{queries:{staleTime:Infinity}}});
          window.linkSettled=()=>client.getQueryCache().getAll().length===2&&client.getQueryCache().getAll().every(q=>q.state.status==='success');
          const base=createRootRoute({component:Outlet});
          const home=createRoute({getParentRoute:()=>base,path:'/',component:()=>React.createElement(QueryClientProvider,{client},React.createElement(EmployeePayLink,{employeeId:'synthetic'}))});
          const record=createRoute({getParentRoute:()=>base,path:'/payroll/employees/$employeeId',staticData:{access:operationAccess['GET /api/v1/payroll/employees/{employeeId}/payslip-draft']}});
          const router=createRouter({routeTree:base.addChildren([home,record]),history:createMemoryHistory({initialEntries:['/']})});
          await router.load();
          root.render(React.createElement('div',{'data-link-state':String(allowed)+String(ready)},React.createElement(RouterProvider,{router,key:String(allowed)+String(ready)})));
        };
        window.drawForm=(current)=>root.render(React.createElement(QueryClientProvider,{client:new QueryClient()},React.createElement(ContractWageForm,{employeeId:'synthetic',current,onClose:()=>root.render(null)})));
        window.draw('held');
      ` : undefined,
      configureServer: vite => { vite.middlewares.use((req, res, next) => {
        if (req.url !== "/") return next();
        res.setHeader("content-type", "text/html"); res.end('<html><body><div id="root"></div><script type="module" src="/payroll-test.js"></script></body></html>');
      }); },
    }],
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage();
  page.on("pageerror", error => errors.push(error.message));
  await page.goto(server.resolvedUrls!.local[0]!);
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

test("draft never claims completeness and only shows sourced, settled amounts", async () => {
  await dom(page.getByText("미완성 초안", { exact: true })).toBeVisible();
  // The server's reason for an uncomputed line is not shown: the blocker list says what to do.
  await dom(page.getByText("원천징수 미계산", { exact: true })).toHaveCount(0);
  await dom(page.getByText("34,567원", { exact: true })).toHaveCount(0);
  for (const mode of ["cited", "blocked", "no-source"]) {
    await page.evaluate(value => (window as unknown as { draw: (value: string) => void }).draw(value), mode);
    await dom(page.getByRole("region", { name: "공제 초안과 근거", exact: true }).getByText("34,567원", { exact: true })).toHaveCount(mode === "blocked" ? 0 : 2);
    await dom(page.getByText("3,456,789원", { exact: true })).toHaveCount(mode === "no-source" ? 0 : 3);
    await dom(page.getByText("확인 불가 · 원천징수 미계산", { exact: true })).toBeVisible();
  }
  expect(errors).toEqual([]);
});

test("the personnel link requires generated payroll access and module readiness", async () => {
  for (const [allowed, ready] of [[false, true], [true, false], [true, true]]) {
    await page.route("**/api/v1/access/me", route => route.fulfill({ json: allowed ? screenAccess("/payroll/setup") : { is_ops: false, entries: [], decisions: {} } }));
    await page.route("**/api/v1/onboarding/modules", route => route.fulfill({ json: [{ key: "payroll", ready, unblock: null }] }));
    await page.evaluate(([allowed, ready]) => (window as unknown as { drawLink: (allowed: boolean, ready: boolean) => void }).drawLink(allowed!, ready!), [allowed!, ready!]);
    await expect.poll(() => page.evaluate(() => (window as unknown as { linkSettled: () => boolean }).linkSettled())).toBe(true);
    await dom(page.locator(`[data-link-state="${String(allowed)}${String(ready)}"]`)).toHaveCount(1);
    await dom(page.getByRole("link", { name: "직원 급여", exact: true })).toHaveCount(allowed && ready ? 1 : 0);
  }
  await dom(page.getByRole("link", { name: "직원 급여" })).toHaveAttribute("href", "/payroll/employees/synthetic");
  expect(errors).toEqual([]);
});

test("an incomplete contract focuses its first invalid fact", async () => {
  const writes: unknown[] = [];
  await page.route("**/api/v1/payroll/employees/*/contract-wages", route => { writes.push(route.request().postDataJSON()); return route.fulfill({ status: 201, json: { id: "synthetic" } }); });
  await page.evaluate(() => (window as unknown as { drawForm: () => void }).drawForm());
  const form = page.getByRole("dialog", { name: t("payroll.employee.record"), exact: true });
  await dom(form.getByRole("button", { name: commitLabel({ kind: "contractWage", mode: "save" }), exact: false })).toBeVisible();
  await form.getByRole("button", { name: commitLabel({ kind: "contractWage", mode: "save" }), exact: false }).click();
  await dom(form.locator("input:invalid").first()).toBeFocused();
  expect(writes).toEqual([]);
});

test("a contract wage drawer closes without a warning once its entries are saved, and warns before they are", async () => {
  await page.route("**/api/v1/payroll/employees/*/contract-wages", route => route.fulfill({ status: 201, json: { id: "synthetic" } }));
  await page.evaluate(() => (window as unknown as { drawForm: () => void }).drawForm());
  const form = page.getByRole("dialog", { name: t("payroll.employee.record"), exact: true });
  const field = (key: "effective" | "amount" | "hours" | "source") => form.getByLabel(t(`payroll.employee.${key}`), { exact: false });
  const close = form.getByRole("button", { name: t("uiSheet.close"), exact: true });
  await field("effective").fill("2026-10-01");
  await form.getByRole("combobox").selectOption("MONTHLY");
  await field("hours").fill("173");
  await field("amount").fill("3456789");
  await field("source").fill("Synthetic contract");
  await close.click();
  await dom(form.getByText(t("composer.unsaved"), { exact: true })).toBeVisible();
  await form.getByRole("button", { name: commitLabel({ kind: "contractWage", mode: "save" }), exact: false }).click();
  await dom(form.getByText(t("payroll.employee.saved"), { exact: true })).toBeVisible();
  // The basis and the hours stay for the next wage: they are saved, not left behind.
  await dom(field("hours")).toHaveValue("173");
  await close.click();
  await dom(form).toHaveCount(0);
});

test("a contract wage far above the one in force is asked about, on the same basis only", async () => {
  await page.evaluate(() => (window as unknown as { drawForm: (current: object) => void }).drawForm({ wage_kind: "MONTHLY", monthly_standard_hours: 209, amount_won: 3_000_000 }));
  const form = page.getByRole("dialog", { name: t("payroll.employee.record"), exact: true });
  const question = form.getByText(t("uiField.farAbove", { now: t("format.krw", { amount: 3_000_000 }), typed: t("format.krw", { amount: 32_000_000 }) }), { exact: true });
  await form.getByLabel(t("payroll.employee.amount"), { exact: false }).fill("32000000");
  await dom(question).toBeVisible();
  await form.getByRole("combobox").selectOption("HOURLY");
  await dom(question).toHaveCount(0);
});

test("blockers list retains attendance and cites the typed minimum-wage failure", async () => {
  for (const [mode, label] of [["below", "최저임금에 미달합니다."], ["incomparable", "최저임금을 비교할 수 없습니다."]] as const) {
    await page.evaluate(value => (window as unknown as { draw: (value: string) => void }).draw(value), mode);
    const blockers = page.getByRole("list", { name: "확인 필요 사항" });
    await dom(blockers.getByText("근태 기록이 충분하지 않습니다.", { exact: true })).toBeVisible();
    const minimum = blockers.getByRole("listitem").filter({ hasText: label });
    await dom(minimum).toBeVisible();
    await dom(minimum.getByRole("link")).toHaveCount(0);
    await dom(minimum.getByText(/https:\/\/example.com\/payroll-source/)).toHaveCount(0);
    await dom(minimum).toContainText("2026. 01. 01.");
    await dom(page.getByText(/raw backend sentence/)).toHaveCount(0);
  }
});
test("the dated minimum-wage rate and notice render in both languages", async () => {
  const draw = (locale: string) => page.evaluate(value => (window as unknown as { drawMinimum: (locale: string) => Promise<void> }).drawMinimum(value), locale);
  try {
    for (const locale of ["en", "ko"] as const) {
      await loadCatalog(locale);
      i18n.set(locale);
      await draw(locale);
      const minimum = page.getByRole("region", { name: t("payroll.employee.minimumWage"), exact: true });
      for (const amount of [10700, 2236300]) await dom(minimum.getByText(t("payroll.employee.won", { amount: fmtNumber(amount) }), { exact: true })).toBeVisible();
      await dom(minimum).toContainText(minimumWageDraft(2027).minimum_wage_check!.instrument.promulgation_ko);
      await dom(page.getByText("MINIMUM_WAGE_BELOW_FLOOR")).toHaveCount(0);
    }
  } finally { i18n.set("ko"); await draw("ko"); }
});

test("held instruments render once per citation cell on mobile", async () => {
  await page.setViewportSize({ width: 390, height: 900 });
  await page.evaluate(() => (window as unknown as { draw: (mode: string) => void }).draw("held"));
  const deductions = page.getByRole("region", { name: "공제 초안과 근거", exact: true });
  await dom(deductions.getByText("근거 확인 필요근거 확인 필요", { exact: true })).toHaveCount(0);
  await dom(deductions.getByText("근거 확인 필요", { exact: true })).toHaveCount(4);
  const minimum = page.getByRole("region", { name: "최저임금 확인", exact: true });
  await dom(minimum.getByRole("link")).toHaveCount(0);
  await dom(minimum.getByText("12,345원", { exact: true })).toHaveCount(0);
  await page.setViewportSize({ width: 1280, height: 720 });
});

test("draft facts hold unsafe amounts", async () => {
  await page.evaluate(() => (window as unknown as { draw: (mode: string) => void }).draw("cited"));
  await dom(page.getByText("12,345원", { exact: true })).toBeVisible();
  await page.evaluate(() => (window as unknown as { draw: (mode: string) => void }).draw("unsafe"));
  await dom(page.getByText("9,007,199,254,740,992원", { exact: true })).toHaveCount(0);
  await dom(page.getByText("1.5원", { exact: true })).toHaveCount(0);
});

test("deductions show identical sources once, preserve distinct facts and never show the register's notes or addresses", async () => {
  await page.waitForFunction(() => "drawSources" in window);
  const deduction = draft.deductions![0]!;
  const identical = Object.fromEntries(Object.entries(deduction.instrument).reverse()) as Instrument;
  const different: Instrument = { name_ko: "모의 분담 고시", article_ko: "모의 제2조", promulgation_ko: "모의 제2호", enforced_on: "2027-01-01", url: "https://example.com/share-source", retrieved_on: "2026-11-01" };
  const variants: [Instrument | null, number][] = [[null, 1], [identical, 1],
    // The address is not shown, so two sources that differ only there read as one.
    ...(Object.keys(different) as (keyof Instrument)[]).map((key): [Instrument, number] => [{ ...deduction.instrument, [key]: different[key] }, key === "url" ? 1 : 2]),
  ];
  const row = page.getByRole("region", { name: "공제 초안과 근거", exact: true }).getByRole("row").filter({ hasText: deduction.label_ko });
  for (const [share, count] of variants) {
    await page.evaluate(value => (window as unknown as { drawSources: (share: Instrument | null) => void }).drawSources(value), share);
    await dom(row.getByText(/^시행 .+ · 확인 /)).toHaveCount(count);
    await dom(row.getByRole("button", { name: "주소 복사", exact: true })).toHaveCount(0);
    await dom(row.getByText(deduction.provenance_ko, { exact: true })).toHaveCount(0);
  }
  expect(errors).toEqual([]);
});
