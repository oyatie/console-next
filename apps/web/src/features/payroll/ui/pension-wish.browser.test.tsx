// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { dropRoutes, startHarness } from "../../../lib/browser-test";

const code = `
import { createElement as e } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider, useQuery } from '@tanstack/react-query';
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from '@tanstack/react-router';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { payrollRunQuery } from '/apps/web/src/features/payroll/api.ts';
import { RunPayslipPreview } from '/apps/web/src/features/payroll/ui/run-console-preview.tsx';
import { RunLifecyclePane } from '/apps/web/src/features/payroll/ui/run-lifecycle-pane.tsx';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
await loadCatalog('ko');
const Page = () => {
  const { data } = useQuery(payrollRunQuery('run', { limit: 1 }));
  if (!data) return null;
  return location.hash ? e(RunLifecyclePane, { tab: 'exceptions', detail: data }) : e(RunPayslipPreview, { detail: data, line: data.lines[0], onRecordPay: () => {} });
};
const router = createRouter({ history: createMemoryHistory(), routeTree: createRootRoute({ component: Page }) });
const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
createRoot(document.getElementById('root')).render(e(QueryClientProvider, { client }, e(RouterProvider, { router })));
`;

let h: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => { await loadCatalog("ko"); h = await startHarness("pension-wish", code); }, 60_000);
afterAll(async () => { await h?.close(); });

const row = (item: string, amount: number, more: object = {}) => ({ code: item, label_ko: "", source_url: "", amount_won: amount, ...more });
const run = (pension: object, taken: number, health: object) => ({
  run: { id: "run", status: "CALCULATED", period_start: "2026-12-01", period_end: "2026-12-31", attribution_month: "2027-01", pay_date: "2027-01-10" },
  lines: [{ id: "line", employee_id: "person", employee_display_name: "Person", employee_company: "Company", bank_account_registered: true, blockers: [], gross_won: 3_200_000,
    total_deductions_won: taken, net_won: 3_200_000 - taken, deductions: [pension, health] }],
  lines_total: 1,
});

test("somebody who starts in the month pays its pension from one tick, and no longer from another", async () => {
  const { page } = h;
  const sent: unknown[] = [];
  let wished = false;
  const next = t("payrollRun.exceptions.pensionReason.NEXT_MONTH");
  const later = { none_because: "NEXT_MONTH" };
  const detail = () => run(wished ? row("NATIONAL_PENSION", 152_000, { by_wish: "FIRST_MONTH" }) : row("NATIONAL_PENSION", 0, later), wished ? 152_000 : 0, row("HEALTH_INSURANCE", 0, later));
  await page.route("**/api/v1/payroll/runs/run?*", route => route.fulfill({ json: detail() }));
  await page.route("**/api/v1/payroll/runs/run/pension-wish", route => {
    const answer = route.request().postDataJSON();
    sent.push(answer);
    wished = answer.wished;
    return route.fulfill({ json: detail() });
  });
  await page.goto(h.url);
  const pension = page.getByRole("row", { name: t("enum.insurer.NPS") });
  const health = page.getByRole("row", { name: t("enum.insurer.NHIS") });
  const tick = page.getByRole("switch", { name: t("payrollRun.pension.firstMonth"), exact: true });
  await expect(pension).toContainText(next, { timeout: 15_000 });
  await expect(health).toContainText(next);
  await tick.click();
  await expect(pension).toContainText("152,000");
  await expect(health).toContainText(next);
  await expect(tick).toBeChecked();
  await expect(tick).toHaveCount(1);
  await expect(pension).toContainText(t("payrollRun.pension.report"));
  await tick.click();
  await expect(pension).toContainText(next);
  await expect(tick).not.toBeChecked();
  expect(sent).toEqual([{ employee_ids: ["person"], wished: true }, { employee_ids: ["person"], wished: false }]);
}, 60_000);

test("over 60, one tick goes on with the pension and pays all of it", async () => {
  const { page } = h;
  await dropRoutes(page);
  const over60 = t("payrollRun.exceptions.pensionReason.OVER_60"), applied = t("payrollRun.pension.applied");
  let wished = false;
  const detail = () => run(wished ? row("NATIONAL_PENSION", 304_000, { by_wish: "AFTER_60" }) : row("NATIONAL_PENSION", 0, { none_because: "OVER_60" }), wished ? 304_000 : 0, row("HEALTH_INSURANCE", 115_040));
  await page.route("**/api/v1/payroll/runs/run?*", route => route.fulfill({ json: detail() }));
  await page.route("**/api/v1/payroll/runs/run/pension-wish", route => { ({ wished } = route.request().postDataJSON()); return route.fulfill({ json: detail() }); });
  await page.goto(h.url);
  const pension = page.getByRole("row", { name: t("enum.insurer.NPS") });
  const tick = page.getByRole("switch", { name: t("payrollRun.pension.after60"), exact: true });
  await expect(pension).toContainText(over60, { timeout: 15_000 });
  await expect(pension).toContainText(applied);
  await tick.click();
  await expect(pension).toContainText("304,000");
  await expect(pension).toContainText(applied);
  await expect(pension).not.toContainText(t("payrollRun.pension.report"));
  await expect(pension).not.toContainText(over60);
  await expect(tick).toBeChecked();
}, 60_000);

test("over 60 with a pension base, the people picked together get one answer", async () => {
  const { page } = h;
  await dropRoutes(page);
  const sent: { employee_ids: string[]; wished: boolean }[] = [];
  const people = [["a", 304_000], ["b", 285_000], ["c", 190_000]] as const;
  const items = () => people.filter(([id]) => !sent.some(answer => answer.employee_ids.includes(id))).map(([id, won]) => ({ id: `question-${id}`, run_id: "run", line_id: `line-${id}`, employee_id: id,
    employee_display_name: `Person ${id}`, kind: "ABSENCE_DEDUCTION", severity: "warn", summary_ko: "", status: "OPEN", detail: { pension_not_insured: true, last_reason: null, continues_won: won, over_65: id === "c" } }));
  const detail = run(row("NATIONAL_PENSION", 0, { none_because: "OVER_60" }), 0, row("HEALTH_INSURANCE", 0));
  await page.route("**/api/v1/payroll/runs/run?*", route => route.fulfill({ json: detail }));
  await page.route("**/api/v1/payroll/runs/run/exceptions?*", route => route.fulfill({ json: { decision_version: `v${sent.length}`, items: items(), total: items().length, open: items().length, limit: 200, offset: 0 } }));
  await page.route("**/api/v1/payroll/runs/run/pension-wish", route => { sent.push(route.request().postDataJSON()); return route.fulfill({ json: detail }); });
  await page.goto("about:blank");
  await page.goto(`${h.url}#questions`);
  await expect(page.getByText(t("payrollRun.exceptions.pensionAfter60", { age: 60 }), { exact: true })).toHaveCount(2, { timeout: 15_000 });
  await expect(page.getByText(t("payrollRun.exceptions.pensionAfter60", { age: 65 }), { exact: true })).toHaveCount(1);
  // What an answer depends on stands once, however many are asked.
  await expect(page.getByText(t("payrollRun.pension.applied"))).toHaveCount(1);
  await expect(page.getByRole("button", { name: t("payrollRun.exceptions.confirm"), exact: true })).toHaveCount(0);
  await page.getByRole("button", { name: t("payrollRun.pension.continue", { amount: "285,000" }), exact: true }).click();
  // The first tick moves no question: a press on its way to one person would answer for another, and it asks nothing first.
  const everyone = page.getByRole("checkbox", { name: t("payrollRun.exceptions.selectAfter60", { count: 2 }), exact: true });
  await expect(everyone).toBeVisible();
  const top = () => page.getByRole("button", { name: t("payrollRun.pension.continue", { amount: "304,000" }), exact: true }).evaluate(button => button.getBoundingClientRect().y);
  const seen = await top();
  await expect(page.getByRole("button", { name: t("payrollRun.pension.stopSelected", { count: 0 }), exact: true })).toBeDisabled();
  await everyone.check();
  expect(await top()).toBe(seen);
  await page.getByRole("button", { name: t("payrollRun.pension.stopSelected", { count: 2 }), exact: true }).click();
  await expect(page.getByText(t("payrollRun.exceptions.empty"))).toBeVisible();
  expect(sent).toEqual([{ employee_ids: ["b"], wished: true }, { employee_ids: ["a", "c"], wished: false }]);
}, 60_000);
