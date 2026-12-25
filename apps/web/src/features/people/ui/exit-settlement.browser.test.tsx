// SPDX-License-Identifier: LicenseRef-Proprietary
import { browserTestOptimizeDeps, dropRoutes } from "../../../lib/browser-test";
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
        import {createElement} from 'react'; import {createRoot} from 'react-dom/client'; import {flushSync} from 'react-dom';
        import {loadCatalog, t} from '@console/i18n';
        import {QueryClient, QueryClientProvider, useQuery} from '@tanstack/react-query';
        import {configure} from '@console/api';
        import {commitLabel} from '/apps/web/src/ui/composer/actions.ts';
        import {caseQuery} from '/apps/web/src/features/people/api.ts';
        import {ExitPaymentTiming} from '/apps/web/src/features/people/ui/exit-payment-plan.tsx';
        import {CaseAxis} from '/apps/web/src/features/people/ui/exit-axis.tsx';
        import Gallery from '/apps/web/src/features/people/ui/exit-settlement.gallery.tsx';
        import '/apps/web/src/app.css';
        await loadCatalog('ko'); const root=createRoot(document.getElementById('root')); root.render(createElement(Gallery));
        const PaidCase=()=>{ const q=useQuery(caseQuery('pay-date-case')); return q.data ? createElement(ExitPaymentTiming,{caseId:'pay-date-case',deadlines:q.data.settlement_deadlines}) : null; };
        window.showPaymentPlan=(statement=false,fromCase=false)=>{
          configure({baseUrl:location.origin});
          root.render(createElement(QueryClientProvider,{key:fromCase?'case':'plan',client:new QueryClient()},fromCase ? createElement(PaidCase) : createElement(ExitPaymentTiming,{
            caseId:'pay-date-case', deadlines:[{kind:'FINAL_PAY',regular_pay_date:'2026-11-25',payment_timing:'OFF_CYCLE_REQUIRED',opens_on:'2026-11-01',due_date:'2026-11-14',deadline_status:'RELEASED',can_plan:true,planned_pay_date:statement?'2026-11-05':undefined,can_submit_run:statement}]
          })));
          return {choose:t('exit.paymentTiming.choose'),save:t('exit.paymentTiming.save'),date:t('exit.paymentTiming.date'),prepare:t('exit.paymentRun.prepare'),submit:t('exit.paymentRun.submit'),
            groupChanged:t('common.failed.code.settlement_pay_group_changed'),
            fields:Object.fromEntries(['gross_entitlement_won','prior_gross_won','prior_net_won','deductions_won','net_won','statutory_ref','statement_evidence_id','destination_evidence_id'].map(k=>[k,t('exit.paymentRun.'+k)]))};
        };
        // The settlement step as the case page draws it: the form follows the case read, which each command refreshes.
        const Live=()=>{ const q=useQuery(caseQuery('settle-case')); return q.data ? createElement(CaseAxis,{c:q.data,onBack:()=>{},onDone:m=>{window.done=m;}}) : null; };
        // A fresh tree each time: a query keeps the client it was first read with.
        let shown=0;
        window.showSettlement=()=>{
          configure({baseUrl:location.origin}); window.done=undefined;
          const client=new QueryClient({defaultOptions:{queries:{retry:false}}}); window.reread=()=>client.fetchQuery(caseQuery('settle-case'));
          flushSync(()=>root.render(createElement(QueryClientProvider,{key:++shown,client},createElement(Live))));
          return {calculate:commitLabel({kind:'settlement',mode:'calculate',count:1}),submit:commitLabel({kind:'settlement',mode:'request',count:1}),
            changed:t('common.failed.code.settlement_inputs_changed'),since:t('common.failed.code.settlement_changed'),mine:t('uiConflict.mine'),current:t('uiConflict.current'),useTheirs:t('uiConflict.useTheirs'),keepMine:t('uiConflict.keepMine'),unverified:t('common.failed.code.settlement_inputs_unverified'),
            whyChanged:t('exit.settlement.why.changed'),whyOutdated:t('exit.settlement.why.outdated'),whyUnverified:t('exit.settlement.why.unverified'),notEligible:t('exit.settlement.notEligible.serviceYears',{threshold:1}),threeMonths:t('exit.settlement.sources.threeMonths'),
            fields:Object.fromEntries(['periodStart','periodEnd','calendarDays','totalWage','ordinaryWage'].map(k=>[k,t('exit.settlement.'+k)]))};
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

test("the exemption figure replaces wage amounts without a review hold", async () => {
  const figures = page.getByRole("region", { name: "산정 결과", exact: true });
  await figures.getByText("퇴직금 미해당 (근속 1년 미만)", { exact: true }).waitFor();
  expect(await figures.getByText("노무사", { exact: false }).count()).toBe(0);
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

type StatementLabels = { prepare: string; submit: string; groupChanged: string; fields: Record<string, string> };
const showStatement = (fromCase = false) => page.evaluate(from => (window as unknown as {
  showPaymentPlan: (statement: boolean, fromCase: boolean) => StatementLabels
}).showPaymentPlan(true, from), fromCase);
const evidence = "a41d45ea-3842-4a6c-9daf-94aa09e35b4a";
const statement = { gross_entitlement_won: 10000, prior_gross_won: 5000, prior_net_won: 4900, deductions_won: 100,
  net_won: 4900, statutory_ref: "Reviewed component statement", statement_evidence_id: evidence, destination_evidence_id: evidence };
const fillStatement = async (labels: StatementLabels) => {
  for (const [key, val] of Object.entries(statement)) await page.getByLabel(labels.fields[key]!).fill(String(val));
};

test("a verified component submits only the reconciled outstanding settlement", async () => {
  const labels = await showStatement();
  await page.getByRole("button", { name: labels.prepare }).click();
  const submit = page.getByRole("button", { name: labels.submit });
  expect(await submit.isDisabled()).toBe(true);
  await fillStatement(labels);
  await page.getByRole("textbox", {name:labels.fields.net_won}).fill("9900");
  expect(await submit.isDisabled()).toBe(true);
  await page.getByRole("textbox", {name:labels.fields.net_won}).fill("4900");
  await page.route("**/exit-cases/pay-date-case/payment-runs", route => route.fulfill({json:{run_id:"run"}}));
  const sent = page.waitForRequest(req => req.method() === "POST" && req.url().endsWith("/payment-runs"));
  await submit.click();
  expect((await sent).postDataJSON()).toEqual({...statement,kind:"FINAL_PAY",planned_pay_date:"2026-11-05"});
});

test("a refused settlement says why after the case it re-read closes the form", async () => {
  await dropRoutes(page);
  let refused = false;
  await page.route("**/api/v1/hr/exit-cases/pay-date-case", route => route.fulfill({ json: { id: "pay-date-case", settlement_deadlines: [
    { kind: "FINAL_PAY", payment_timing: "OFF_CYCLE_REQUIRED", planned_pay_date: "2026-11-05", can_submit_run: !refused },
  ] } }));
  await page.route("**/exit-cases/pay-date-case/payment-runs", route => {
    refused = true;
    return route.fulfill({ status: 409, json: { error: { code: "settlement_pay_group_changed", message: "server words" } } });
  });
  const labels = await showStatement(true);
  await page.getByRole("button", { name: labels.prepare }).click();
  await fillStatement(labels);
  const submit = page.getByRole("button", { name: labels.submit });
  await submit.click();
  await submit.waitFor({ state: "detached" });
  expect(await page.getByText(labels.groupChanged).count()).toBe(1);
});

type Labels = { calculate: string; submit: string; changed: string; since: string; mine: string; current: string; useTheirs: string; keepMine: string; unverified: string; whyChanged: string; whyOutdated: string; whyUnverified: string; notEligible: string; threeMonths: string; fields: Record<string, string> };
const showSettlement = async () => {
  await page.waitForFunction(() => "showSettlement" in window);
  return page.evaluate(() => (window as unknown as { showSettlement: () => Labels }).showSettlement());
};
const settled = { insurance_loss_payload: {}, approval_payload: {}, generated_at: "2026-10-14T00:00:00Z", certification_status: "UNCERTIFIED_DRAFT" };
const wages = { average_wage_period_start: "2026-07-13", average_wage_period_end: "2026-10-12", average_wage_calendar_days: 92, average_wage_total_won: 9_200_000, monthly_ordinary_wage_won: 3_000_000 };
const exitCase = (status: string, settlement_package: object) => ({
  id: "settle-case", employee_id: "settle-person", employee_name: "Synthetic Person", effective_exit_date: "2026-10-13", exit_event_state: "APPLIED", status, settlement_package,
  next_actions: [{ key: "prepare_settlement" }],
});
/** Serves the case read from `now()` and answers each draft or submit with `answer`, recording what was sent. */
async function serve(now: () => object, answer: (body: { submit: boolean; settlement_input?: object }) => { status?: number; json: object }) {
  await dropRoutes(page);
  const sent: object[] = [];
  await page.route("**/api/v1/hr/exit-cases/settle-case", route => route.fulfill({ json: now() }));
  await page.route("**/api/v1/hr/exit-cases/settle-case/approval-draft", route => {
    const body = route.request().postDataJSON();
    sent.push(body);
    return route.fulfill(answer(body));
  });
  return sent;
}

// Refused because the inputs changed, or because the figures were computed before their inputs were kept: either
// way they are not shown as current, the reason says which, and calculating them again clears it.
for (const code of ["settlement_inputs_changed", "settlement_inputs_unverified"] as const)
test(`a submit refused with ${code} clears once the figures are calculated again, then submits`, async () => {
  let current = exitCase("APPROVAL_DRAFTED", { id: "package", status: "APPROVAL_DRAFTED", ...settled, missing_source_fields: [], service_days: 731, statutory_basis: {}, severance_pay_won: 4_567_890, ...wages });
  let refused = false;
  const sent = await serve(() => current, (body) => {
    if (body.submit && !refused) { refused = true; return { status: 409, json: { error: { code, message: "server words" } } }; }
    if (body.submit) current = { ...current, status: "SUBMITTED" };
    return { json: current };
  });
  const labels = await showSettlement();
  const [refusal, why] = code === "settlement_inputs_changed" ? [labels.changed, labels.whyOutdated] : [labels.unverified, labels.whyUnverified];
  const submit = page.getByRole("button", { name: labels.submit, exact: true });
  await page.getByText("4,567,890").first().waitFor();
  await submit.click();
  await page.getByText(refusal).waitFor();
  await page.getByText(why).first().waitFor();
  expect(await page.getByText(labels.whyChanged).count(), "nothing was typed here").toBe(0);
  expect(await page.getByText("4,567,890").count()).toBe(0);
  await page.getByRole("button", { name: labels.calculate, exact: true }).click();
  // Calculated again: the refusal is gone and submit is open, before anything is sent again.
  await page.getByText(refusal).waitFor({ state: "detached" });
  await page.getByText("4,567,890").first().waitFor();
  expect(await submit.getAttribute("aria-disabled")).toBeNull();
  await submit.click();
  await page.waitForFunction(() => (window as unknown as { done?: string }).done !== undefined);
  const { generated_at: expected_generated_at } = settled;
  expect(sent).toEqual([{ submit: true, expected_generated_at }, { submit: false, settlement_input: wages, expected_generated_at }, { submit: true, expected_generated_at }]);
});

// What a colleague saved while this page was open.
const theirs = { ...wages, average_wage_total_won: 11_000_000, monthly_ordinary_wage_won: 3_300_000 };
const later = { generated_at: "2026-10-14T00:05:00Z", generated_by: "colleague", generated_by_name: "Colleague" };
const drafted = (more: object = {}) => exitCase("APPROVAL_DRAFTED", { id: "package", status: "APPROVAL_DRAFTED", ...settled, missing_source_fields: [], service_days: 731, statutory_basis: {}, severance_pay_won: 4_567_890, ...wages, ...more });
const corrected = drafted({ ...theirs, ...later, severance_pay_won: 5_678_901 });
const conflict = { status: 409, json: { error: { code: "settlement_changed", message: "server words" } } };

test("a settlement somebody else calculated since is not filed before it was on the screen", async () => {
  let current: object = drafted();
  const sent = await serve(() => current, () => {
    if (sent.length > 1) return { json: (current = { ...corrected, status: "SUBMITTED", next_actions: [] }) };
    current = corrected;
    return conflict;
  });
  const labels = await showSettlement();
  await page.getByText("4,567,890").first().waitFor();
  const submit = page.getByRole("button", { name: labels.submit, exact: true });
  await submit.click();
  await page.getByText(labels.since).waitFor();
  await page.getByText("5,678,901").first().waitFor();
  expect(await submit.isDisabled(), "a press already on its way does not file them").toBe(true);
  await page.getByText(/^Colleague/).waitFor();
  expect(await page.getByRole("textbox", { name: labels.fields.totalWage }).inputValue()).toBe("11,000,000");
  await submit.click();
  await page.waitForFunction(() => (window as unknown as { done?: string }).done !== undefined);
  expect(sent).toEqual([settled, later].map(({ generated_at }) => ({ submit: true, expected_generated_at: generated_at })));
});

// Two people have the settlement open and the other one saves. The page that comes second replaces nothing: untouched,
// it takes the other's wages; with something typed, both stand side by side and one press takes one or the other. The
// first save of all also moves the case on a step, which keeps the form.
test.each([["drafted", null], ["drafted", "mine"], ["without wages", "theirs"]] as const)("%s, choosing %s: a save replaces no wages somebody else saved since", async (start, choice) => {
  const opened = start === "drafted" ? drafted() : exitCase("HQ_CONFIRMED", { id: "package", status: "NEEDS_SOURCE", ...settled, missing_source_fields: [], statutory_basis: {} });
  let current: object = opened;
  const sent = await serve(() => current, () => sent.length > 1 ? { json: current } : conflict);
  const labels = await showSettlement();
  const field = (name: string) => page.getByRole("textbox", { name: labels.fields[name] });
  const calculate = page.getByRole("button", { name: labels.calculate, exact: true });
  await field("totalWage").waitFor();
  if (start !== "drafted") for (const [k, v] of [["periodStart", wages.average_wage_period_start], ["periodEnd", wages.average_wage_period_end], ["calendarDays", "92"], ["ordinaryWage", "3000000"]] as const) {
    await field(k).fill(v);
    await field(k).press("Tab");
  }
  if (choice) await field("totalWage").fill("9500000");
  const typed = { ...wages, average_wage_total_won: choice ? 9_500_000 : 9_200_000 };
  current = corrected;
  await calculate.click();
  await page.getByText(/^Colleague/).waitFor();
  if (choice) {
    expect(await page.getByRole("status").getByRole("listitem").allInnerTexts()).toEqual([
      `${labels.fields.totalWage} · ${labels.mine} 9,500,000 · ${labels.current} 11,000,000`,
      `${labels.fields.ordinaryWage} · ${labels.mine} 3,000,000 · ${labels.current} 3,300,000`,
    ]);
    expect(await field("totalWage").inputValue()).toBe("9,500,000");
    await calculate.click();
    expect(sent, "nothing is sent while the choice is open").toHaveLength(1);
    const theirsButton = page.getByRole("button", { name: labels.useTheirs, exact: true });
    expect(await theirsButton.evaluate(node => node === document.activeElement), "the press leads to the choice").toBe(true);
    await (choice === "theirs" ? theirsButton : page.getByRole("button", { name: labels.keepMine, exact: true })).click();
    await theirsButton.waitFor({ state: "detached" });
  } else await page.getByText(labels.since).waitFor();
  expect(await page.getByText(labels.whyChanged).count(), "said only of what was typed here").toBe(choice === "mine" ? 1 : 0);
  await calculate.click();
  await expect.poll(() => sent.length).toBe(2);
  expect(sent).toEqual([
    { submit: false, settlement_input: typed, expected_generated_at: settled.generated_at },
    { submit: false, settlement_input: choice === "mine" ? typed : theirs, expected_generated_at: later.generated_at },
  ]);
});

// Untouched, or with the same amount typed another way, it takes them. Text that reads as no number equals none and is not sent.
test.each([[null, 0], ["9,200,000.00", 0], ["011,000,000", 0], ["11,000,000.00", 0], ["9,200,000 9,100,000", 1]] as const)("a settlement read again shows what somebody else saved, and who; with %s typed there are %i choices to make", async (typed, choices) => {
  let current: object = drafted();
  const sent = await serve(() => current, () => ({ json: current }));
  const labels = await showSettlement();
  const total = page.getByRole("textbox", { name: labels.fields.totalWage });
  await (typed ? total.fill(typed) : total.waitFor());
  current = drafted({ ...later, average_wage_total_won: 11_000_000, severance_pay_won: 5_678_901 });
  await page.evaluate(() => (window as unknown as { reread: () => Promise<void> }).reread());
  await page.getByText(/^Colleague/).waitFor();
  const keepMine = page.getByRole("button", { name: labels.keepMine, exact: true });
  expect(await keepMine.count()).toBe(choices);
  await page.getByText("5,678,901").first().waitFor({ state: choices ? "detached" : "visible" });
  if (!choices) return expect([await total.inputValue(), await page.getByText(labels.whyChanged).count()]).toEqual(["11,000,000", 0]);
  await page.getByText(`${labels.fields.totalWage} · ${labels.mine} ${typed} · ${labels.current} 11,000,000`).waitFor();
  await keepMine.click();
  await page.getByRole("button", { name: labels.calculate, exact: true }).click();
  await page.locator('[aria-invalid="true"]').waitFor();
  expect(sent).toHaveLength(0);
});

test("an amount pasted from a sheet with zero decimals is the figure that was calculated, so it can be submitted", async () => {
  const current = exitCase("APPROVAL_DRAFTED", { id: "package", status: "APPROVAL_DRAFTED", ...settled, missing_source_fields: [], service_days: 731, statutory_basis: {}, severance_pay_won: 4_567_890, ...wages });
  await serve(() => current, () => ({ json: current }));
  const labels = await showSettlement();
  const submit = page.getByRole("button", { name: labels.submit, exact: true });
  const total = page.getByRole("textbox", { name: labels.fields.totalWage });
  await total.fill("9,200,001.00");
  expect(await submit.getAttribute("aria-disabled")).toBe("true");
  await total.fill("9,200,000.00");
  expect(await submit.getAttribute("aria-disabled")).toBeNull();
});

test("a not-eligible settlement whose person became eligible asks for the wage figures once saved", async () => {
  const rules = { calculation_references: { rules: [{ code: "SEVERANCE_MIN_SERVICE_YEARS", effective_from: "2026-01-01", citation: { instrument_ko: "Test statute", article_ko: "Test article" } }] } };
  let current = exitCase("APPROVAL_DRAFTED", { id: "package", status: "APPROVAL_DRAFTED", ...settled, missing_source_fields: [], service_days: 1, severance_pay_won: 0,
    statutory_basis: { ...rules, severance_eligibility: { outcome: "NOT_ELIGIBLE", reason: "UNDER_SERVICE_YEARS", threshold: { num: 1, den: 1 } } } });
  // What the server answers once the service start moved back: the package kept, needing the wage figures.
  const needing = exitCase("HQ_CONFIRMED", { id: "package", status: "NEEDS_SOURCE", ...settled, service_days: 731, statutory_basis: rules,
    missing_source_fields: ["average_wage_period_start", "average_wage_period_end", "average_wage_calendar_days", "average_wage_total_won", "pre_exit_three_month_wage_sources"] });
  const sent = await serve(() => current, () => { current = needing; return { json: current }; });
  const labels = await showSettlement();
  await page.getByText(labels.notEligible).first().waitFor();
  expect(await page.getByRole("textbox", { name: labels.fields.totalWage }).count()).toBe(0);
  await page.getByRole("button", { name: labels.calculate, exact: true }).click();
  const total = page.getByRole("textbox", { name: labels.fields.totalWage });
  await total.waitFor();
  expect(await page.getByText(labels.threeMonths).count()).toBe(1);
  // Asked for, not yet wrong: nothing is marked before the operator has tried to save the figures.
  expect(await page.locator('[aria-invalid="true"]').count()).toBe(0);
  expect(await page.getByRole("button", { name: labels.submit, exact: true }).getAttribute("aria-disabled")).toBe("true");
  for (const [key, value] of [["periodStart", wages.average_wage_period_start], ["periodEnd", wages.average_wage_period_end]] as const) {
    await page.getByRole("textbox", { name: labels.fields[key] }).fill(value);
    await page.getByRole("textbox", { name: labels.fields[key] }).press("Tab");
  }
  await page.getByRole("textbox", { name: labels.fields.calendarDays }).fill("92");
  await page.getByRole("textbox", { name: labels.fields.ordinaryWage }).fill("3000000");
  // Two cells in one box are neither joined nor dropped: the box says so and nothing is sent.
  await total.fill("9,200,000 9,100,000");
  await page.getByRole("button", { name: labels.calculate, exact: true }).click();
  await page.locator('[aria-invalid="true"]').waitFor();
  expect(await total.getAttribute("aria-invalid")).toBe("true");
  expect(sent).toHaveLength(1);
  await total.fill("");
  await total.pressSequentially("9200000.00");
  await page.getByRole("button", { name: labels.calculate, exact: true }).click();
  await expect.poll(() => sent.length).toBe(2);
  const { generated_at: expected_generated_at } = settled;
  expect(sent).toEqual([{ submit: false, expected_generated_at }, { submit: false, settlement_input: wages, expected_generated_at }]);
});
