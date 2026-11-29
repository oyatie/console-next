// SPDX-License-Identifier: LicenseRef-Proprietary
import { browserTestOptimizeDeps } from "../../../lib/browser-test";
import { resolve } from "node:path";
import { realpathSync } from "node:fs";
import { chromium, type Browser, type Page } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { afterAll, beforeAll, expect, test } from "vitest";

let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  server = await createServer({ configFile: false, cacheDir: ".cache/exit-settlement-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{ name: "settlement-test", resolveId: id => id === "/settlement-test.js" ? "\0settlement-test" : undefined,
      load: id => id === "\0settlement-test" ? `
        import {createElement} from 'react'; import {createRoot} from 'react-dom/client';
        import {loadCatalog, t} from '@console/i18n';
        import {QueryClient, QueryClientProvider} from '@tanstack/react-query';
        import {configure} from '@console/api';
        import {ExitPaymentTiming} from '/apps/web/src/features/people/ui/exit-payment-plan.tsx';
        import Gallery from '/apps/web/src/features/people/ui/exit-settlement.gallery.tsx';
        import '/apps/web/src/app.css';
        await loadCatalog('ko'); const root=createRoot(document.getElementById('root')); root.render(createElement(Gallery));
        window.showPaymentPlan=(statement=false)=>{
          configure({baseUrl:location.origin});
          root.render(createElement(QueryClientProvider,{client:new QueryClient()},createElement(ExitPaymentTiming,{
            caseId:'pay-date-case', deadlines:[{kind:'FINAL_PAY',regular_pay_date:'2026-11-25',payment_timing:'OFF_CYCLE_REQUIRED',opens_on:'2026-11-01',due_date:'2026-11-14',deadline_status:'RELEASED',can_plan:true,planned_pay_date:statement?'2026-11-05':undefined,can_submit_run:statement}]
          })));
          return {choose:t('exit.paymentTiming.choose'),save:t('exit.paymentTiming.save'),date:t('exit.paymentTiming.date'),prepare:t('exit.paymentRun.prepare'),submit:t('exit.paymentRun.submit'),
            fields:Object.fromEntries(['gross_entitlement_won','prior_gross_won','prior_net_won','deductions_won','net_won','statutory_ref','statement_evidence_id','destination_evidence_id'].map(k=>[k,t('exit.paymentRun.'+k)]))};
        };
      ` : undefined,
      configureServer: vite => { vite.middlewares.use((req, res, next) => {
        if (req.url !== "/settlement-test") return next();
        res.setHeader("Content-Type", "text/html"); res.end('<div id="root"></div><script type="module" src="/settlement-test.js"></script>');
      }); },
    }],
  });
  await server.listen(); browser = await chromium.launch(); page = await browser.newPage();
  await page.goto(`${server.resolvedUrls!.local[0]}settlement-test`);
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

test("the exemption figure replaces wage amounts and retains the review hold", async () => {
  const figures = page.getByRole("region", { name: "산정 결과", exact: true });
  await figures.getByText("퇴직금 미해당 (근속 1년 미만)", { exact: true }).waitFor();
  expect(await figures.getByText("노무사 검토 전", { exact: false }).count()).toBe(1);
  expect(await figures.getByRole("group", { name: "평균임금 (1일)", exact: true }).count()).toBe(0);
  await figures.locator("summary").click();
  expect(await figures.getByText(/검증 법령 · 검증 조항/).isVisible()).toBe(true);
});

test("a regular payday beyond the limit opens a blank plan and saves the operator's earlier date", async () => {
  const labels = await page.evaluate(() => (window as unknown as { showPaymentPlan: () => { choose: string; save: string; date: string } }).showPaymentPlan());
  await page.getByRole("button", { name: labels.choose }).click();
  const input = page.getByRole("textbox");
  expect(await input.inputValue()).toBe("");
  const save = page.getByRole("button", { name: labels.save });
  expect(await save.isDisabled()).toBe(true);
  await input.fill("2026-11-05");
  await input.press("Tab");
  await page.route("**/exit-cases/pay-date-case/payment-date", route => route.fulfill({ status: 204 }));
  const sent = page.waitForRequest(req => req.method() === "PUT" && req.url().endsWith("/payment-date"));
  await save.click();
  expect((await sent).postDataJSON()).toEqual({ kind: "FINAL_PAY", planned_pay_date: "2026-11-05", expected_pay_date: null });
});

test("a verified component submits only the reconciled outstanding settlement", async () => {
  const labels = await page.evaluate(() => (window as unknown as {
    showPaymentPlan: (statement: boolean) => { prepare: string; submit: string; fields: Record<string,string> }
  }).showPaymentPlan(true));
  await page.getByRole("button", { name: labels.prepare }).click();
  const evidence = "a41d45ea-3842-4a6c-9daf-94aa09e35b4a";
  const statement = { gross_entitlement_won: 10000, prior_gross_won: 5000, prior_net_won: 4900, deductions_won: 100,
    net_won: 4900, statutory_ref: "Reviewed component statement", statement_evidence_id: evidence, destination_evidence_id: evidence };
  const submit = page.getByRole("button", { name: labels.submit });
  expect(await submit.isDisabled()).toBe(true);
  for (const [key,val] of Object.entries(statement)) await page.getByLabel(labels.fields[key]!).fill(String(val));
  await page.getByRole("textbox", {name:labels.fields.net_won}).fill("9900");
  expect(await submit.isDisabled()).toBe(true);
  await page.getByRole("textbox", {name:labels.fields.net_won}).fill("4900");
  await page.route("**/exit-cases/pay-date-case/payment-runs", route => route.fulfill({json:{run_id:"run"}}));
  const sent = page.waitForRequest(req => req.method() === "POST" && req.url().endsWith("/payment-runs"));
  await submit.click();
  expect((await sent).postDataJSON()).toEqual({...statement,kind:"FINAL_PAY",planned_pay_date:"2026-11-05"});
});
