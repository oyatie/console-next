// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { startHarness } from "../../../lib/browser-test";

const code = `
import { createElement as e } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from '@tanstack/react-router';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { PayrollRunCreateConsole } from '/apps/web/src/features/payroll/ui/run-create-console.tsx';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
await loadCatalog('ko');
const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ['/payroll/runs/new'] }) });
const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
createRoot(document.getElementById('root')).render(e(QueryClientProvider, { client }, e(RouterContextProvider, { router }, e(PayrollRunCreateConsole))));
`;

const [ENTITY, GROUP] = ["00000000-0000-4000-8000-000000000002", "00000000-0000-4000-8000-000000000003"] as const;
let h: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => { await loadCatalog("ko"); h = await startHarness("run-create-console", code); }, 60_000);
afterAll(async () => { await h?.close(); });

const group = { id: GROUP, legal_entity_id: ENTITY, name: "Monthly", pay_date_rule: { day: 25, month_offset: 0, non_business_day: "PREVIOUS" },
  base_period: { start_day: "FIRST", month_offset: 0 }, variable_period: { start_day: "FIRST", month_offset: 0 }, proration: "CALENDAR_DAYS" };
const preview = { pay_group_id: GROUP, kind: "REGULAR", legal_entity_id: ENTITY, attribution_month: "2026-12", pay_date: "2026-12-24", pay_date_clamped: false,
  period_start: "2026-12-01", period_end: "2026-12-31", variable_period_start: "2026-12-01", variable_period_end: "2026-12-31" };

test("people placed after the period are not sent to the empty queue, and a run without people is refused in words", async () => {
  await h.page.route("**/api/v1/**", route => {
    const { pathname } = new URL(route.request().url());
    if (route.request().method() === "POST") return route.fulfill({ status: 409, json: { error: { code: "payroll_run_without_people", message: "" } } });
    return route.fulfill({ json: pathname.endsWith("/pay-groups") ? { legal_entities: [{ id: ENTITY, name: "Entity" }], items: [group] }
      : pathname.endsWith("/runs/preview") ? { ...preview, people_without_legal_entity: 5, people_placed_later: 4 } : { items: [] } });
  });
  await h.page.goto(h.url);
  await h.page.getByText("Monthly", { exact: true }).click();
  await h.page.getByText(t("payroll.create.kind.REGULAR"), { exact: true }).click();
  // Only the one who is in the queue is sent there; of the other four it says what to do.
  await expect(h.page.getByRole("link", { name: t("payroll.create.leftOutCount", { count: 1 }), exact: true })).toHaveAttribute("href", "/people/unplaced");
  await expect(h.page.getByText(t("payroll.create.placedLaterDo", { count: 4 }), { exact: true })).toBeVisible();
  await h.page.getByRole("button", { name: t("payroll.create.submit"), exact: true }).click();
  await expect(h.page.getByText(t("payroll.create.refuse.payroll_run_without_people"))).toBeVisible();
});
