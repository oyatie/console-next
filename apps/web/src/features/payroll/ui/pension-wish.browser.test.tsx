// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { startHarness } from "../../../lib/browser-test";

const code = `
import { createElement as e } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider, useQuery } from '@tanstack/react-query';
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from '@tanstack/react-router';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { payrollRunQuery } from '/apps/web/src/features/payroll/api.ts';
import { RunPayslipPreview } from '/apps/web/src/features/payroll/ui/run-console-preview.tsx';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
await loadCatalog('ko');
const Page = () => {
  const { data } = useQuery(payrollRunQuery('run', { limit: 1 }));
  return data ? e(RunPayslipPreview, { detail: data, line: data.lines[0], onRecordPay: () => {} }) : null;
};
const router = createRouter({ history: createMemoryHistory(), routeTree: createRootRoute({ component: Page }) });
const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
createRoot(document.getElementById('root')).render(e(QueryClientProvider, { client }, e(RouterProvider, { router })));
`;

let h: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => { await loadCatalog("ko"); h = await startHarness("first-month-pension", code); }, 60_000);
afterAll(async () => { await h?.close(); });

test("somebody who starts in the month pays its pension from one tick, and no longer from another", async () => {
  const { page } = h;
  const sent: unknown[] = [];
  let wished = false;
  const row = (codeOf: string, amount: number, because?: string) => ({ code: codeOf, label_ko: "", source_url: "", amount_won: amount, ...(because ? { none_because: because } : {}) });
  const run = () => ({
    run: { id: "run", status: "CALCULATED", period_start: "2026-12-01", period_end: "2026-12-31", attribution_month: "2027-01", pay_date: "2027-01-10" },
    lines: [{ id: "line", employee_id: "person", employee_display_name: "Person", employee_company: "Company", bank_account_registered: true, blockers: [], gross_won: 3_200_000,
      total_deductions_won: wished ? 152_000 : 0, net_won: wished ? 3_048_000 : 3_200_000, pension_first_month: wished,
      deductions: [wished ? row("NATIONAL_PENSION", 152_000) : row("NATIONAL_PENSION", 0, "NEXT_MONTH"), row("HEALTH_INSURANCE", 0, "NEXT_MONTH")] }],
    lines_total: 1,
  });
  await page.route("**/api/v1/payroll/runs/run?*", route => route.fulfill({ json: run() }));
  await page.route("**/api/v1/payroll/runs/run/first-month-pension", route => {
    const answer = route.request().postDataJSON();
    sent.push(answer);
    wished = answer.wished;
    return route.fulfill({ json: run() });
  });
  await page.goto(h.url);
  const pension = page.getByRole("row", { name: t("enum.insurer.NPS") });
  const health = page.getByRole("row", { name: t("enum.insurer.NHIS") });
  const tick = page.getByRole("switch", { name: t("payrollRun.pension.firstMonth"), exact: true });
  const next = t("payrollRun.exceptions.pensionReason.NEXT_MONTH");
  await expect(pension).toContainText(next, { timeout: 15_000 });
  await expect(health).toContainText(next);
  await tick.click();
  await expect(pension).toContainText("152,000");
  await expect(health).toContainText(next);
  await expect(tick).toBeChecked();
  await expect(tick).toHaveCount(1);
  await tick.click();
  await expect(pension).toContainText(next);
  await expect(tick).not.toBeChecked();
  expect(sent).toEqual([{ employee_id: "person", wished: true }, { employee_id: "person", wished: false }]);
}, 60_000);
