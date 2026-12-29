// SPDX-License-Identifier: LicenseRef-Proprietary
import { browserTestOptimizeDeps } from "../../../lib/browser-test";
import { resolve } from "node:path";
import { realpathSync } from "node:fs";
import { chromium, expect as element, type Browser, type Page } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { afterAll, beforeAll, expect, test } from "vitest";

type Labels = Record<"daily" | "days" | "hourly" | "paid" | "recorded" | "save" | "farAbove" | "wage" | "wageWhole" | "whole", string>;
let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  server = await createServer({ configFile: false, cacheDir: ".cache/contract-form-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{ name: "contract-form-test", resolveId: id => id === "/contract-form-test.js" ? "\0contract-form-test" : undefined,
      load: id => id === "\0contract-form-test" ? `
        import {createElement} from 'react'; import {flushSync} from 'react-dom'; import {createRoot} from 'react-dom/client';
        import {loadCatalog, t} from '@console/i18n';
        import {QueryClient, QueryClientProvider} from '@tanstack/react-query';
        import {configure} from '@console/api';
        import {ContractForm} from '/apps/web/src/features/people/ui/contract-form.tsx';
        import '/apps/web/src/app.css';
        await loadCatalog('ko'); configure({baseUrl:location.origin});
        const root=createRoot(document.getElementById('root'));
        const base={id:'c-1',kind:'OPEN_ENDED',start_date:'2026-01-02',end_date:null,wage_won:3000000,pay_unit:'MONTHLY',
          weekly_minutes:1920,supersedes_id:null,superseded_by:null,in_force:true,created_at:'2026-01-02T00:00:00Z'};
        // Each test gets a fresh form, committed before it reads one: the previous test's form must not answer.
        window.correct=(schedule)=>{
          flushSync(()=>root.render(createElement(QueryClientProvider,{client:new QueryClient()},createElement(ContractForm,{
            key:Math.random(), employeeId:'e-1', name:'Synthetic', of:{...base,...schedule}, payClosed:schedule.pay_withheld, onClose:()=>{}, onCorrect:()=>{}}))));
          return {wage:t('facts.contract.wage'),daily:t('facts.contract.daily'),days:t('facts.contract.days'),paid:t('facts.contract.paid'),
            save:t('facts.contract.saveCorrection'),wageWhole:t('facts.contract.error.wageWhole'),whole:t('facts.contract.error.scheduleWhole'),
            hourly:t('enum.payUnit.HOURLY'),recorded:t('uiField.recorded',{value:t('facts.contracts.wage',{unit:t('enum.payUnit.MONTHLY'),amount:'3,000,000'})}),farAbove:t('uiField.farAbove',{now:t('format.krw',{amount:3000000}),typed:t('format.krw',{amount:30000000})})};
        };
      ` : undefined,
      configureServer: vite => { vite.middlewares.use((req, res, next) => {
        if (req.url !== "/contract-form-test") return next();
        res.setHeader("Content-Type", "text/html"); res.end('<div id="root"></div><script type="module" src="/contract-form-test.js"></script>');
      }); },
    }],
  });
  await server.listen(); browser = await chromium.launch(); page = await browser.newPage();
  await page.goto(`${server.resolvedUrls!.local[0]}contract-form-test`);
  await page.waitForFunction(() => "correct" in window);
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

const correct = (schedule: object) =>
  page.evaluate((s) => (window as unknown as { correct: (s: object) => Labels }).correct(s), schedule);

test("a correction records the contract's working day in minutes, and a part of one is held at the field", async () => {
  const l = await correct({});
  const sent: unknown[] = [];
  await page.route("**/api/v1/employees/e-1/contracts", route => { sent.push(route.request().postDataJSON()); return route.fulfill({ status: 201, json: {} }); });
  await page.getByLabel(l.daily, { exact: false }).fill("8");
  await page.getByRole("button", { name: l.save }).click();
  expect(await page.getByText(l.whole, { exact: true }).count()).toBe(2);
  expect(sent).toEqual([]);
  await page.getByLabel(l.days, { exact: false }).fill("4");
  await page.getByLabel(l.paid, { exact: false }).fill("6.4");
  const request = page.waitForRequest(req => req.method() === "POST" && req.url().endsWith("/contracts"));
  await page.getByRole("button", { name: l.save }).click();
  expect((await request).postDataJSON()).toMatchObject({ weekly_minutes: 1920, daily_minutes: 480, scheduled_days_per_week: 4, weekly_paid_minutes: 384, supersedes_id: "c-1" });
});

test("a correction starts from the recorded working day", async () => {
  const l = await correct({ daily_minutes: 360, scheduled_days_per_week: 5, weekly_paid_minutes: 0, weekly_minutes: 1800 });
  expect(await page.getByLabel(l.daily, { exact: false }).inputValue()).toBe("6");
  expect(await page.getByLabel(l.days, { exact: false }).inputValue()).toBe("5");
  expect(await page.getByLabel(l.paid, { exact: false }).inputValue()).toBe("0");
});

// Payroll reads this wage. A cell copied from a sheet keeps its shown decimals.
test("amounts and hours typed or pasted in the form are sent at their own size, and what cannot be read is refused in sight", async () => {
  const l = await correct({ daily_minutes: 480, scheduled_days_per_week: 4, weekly_paid_minutes: 30 });
  const sent: unknown[] = [];
  await page.route("**/api/v1/employees/e-1/contracts", route => { sent.push(route.request().postDataJSON()); return route.fulfill({ status: 201, json: {} }); });
  const wage = page.getByRole("textbox", { name: new RegExp(`^${l.wage}`) }).first();
  const paid = page.getByLabel(l.paid, { exact: false });
  await wage.fill("3300000.5");
  await page.getByRole("button", { name: l.save }).click();
  await element(page.getByText(l.wageWhole, { exact: true })).toBeVisible();
  await element(wage).toHaveValue("3300000.5");
  expect(sent).toEqual([]);
  await wage.fill("");
  await wage.pressSequentially("3200000.00");
  // Paid hours read back as h:mm: taking the last digit out and typing it again leaves half an hour, not thirty hours.
  await element(paid).toHaveValue("0:30");
  await paid.press("End");
  await paid.press("Backspace");
  await paid.press("0");
  const request = page.waitForRequest("**/api/v1/employees/e-1/contracts");
  await page.getByRole("button", { name: l.save }).click();
  expect((await request).postDataJSON()).toMatchObject({ wage_won: 3200000, weekly_paid_minutes: 30, scheduled_days_per_week: 4 });
  await page.unroute("**/api/v1/employees/e-1/contracts");
});

test("a correction by somebody who was not shown the wage neither asks for it nor sends it", async () => {
  const l = await correct({ wage_won: undefined, pay_unit: undefined, pay_withheld: true });
  const sent: Record<string, unknown>[] = [];
  await page.route("**/api/v1/employees/e-1/contracts", route => { sent.push(route.request().postDataJSON()); return route.fulfill({ status: 201, json: {} }); });
  expect(await page.getByLabel(l.wage, { exact: false }).count()).toBe(0);
  await page.getByRole("button", { name: l.save }).click();
  await element.poll(() => sent.length).toBe(1);
  expect(sent[0]).toMatchObject({ kind: "OPEN_ENDED", supersedes_id: "c-1" });
  expect(sent[0]).not.toHaveProperty("wage_won");
  expect(sent[0]).not.toHaveProperty("pay_unit");
  await page.unroute("**/api/v1/employees/e-1/contracts");
});

test("a wage and a number of days clicked into are typed over, and a wage far above the one on record is asked about", async () => {
  const l = await correct({ daily_minutes: 480, scheduled_days_per_week: 4, weekly_paid_minutes: 0 });
  const wage = page.getByRole("textbox", { name: new RegExp(`^${l.wage}`) }).first();
  const question = page.getByText(l.farAbove, { exact: true });
  const recorded = page.getByText(l.recorded, { exact: true });
  await element(recorded).toBeVisible();
  await wage.click();
  await page.keyboard.type("30000000");
  await element(question).toBeVisible();
  await element(recorded).toHaveCount(0);
  // Another unit is another amount: nothing to compare.
  await page.getByRole("radio", { name: l.hourly }).press("Space");
  await element(question).toHaveCount(0);
  await wage.click();
  await page.keyboard.type("2800000");
  await element(wage).toHaveValue("2800000");
  const days = page.getByLabel(l.days, { exact: false });
  await days.click();
  await page.keyboard.type("3");
  await element(days).toHaveValue("3");
});
