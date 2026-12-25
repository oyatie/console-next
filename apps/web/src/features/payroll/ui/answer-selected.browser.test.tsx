// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { pressOnceDrawn, startHarness } from "../../../lib/browser-test";

const code = `
import { createElement as e } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from '@tanstack/react-router';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { RunLifecyclePane } from '/apps/web/src/features/payroll/ui/run-lifecycle-pane.tsx';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
await loadCatalog('ko');
const detail = { run: { id: 'run', status: 'CALCULATED' }, lines: [], disbursement: null };
const router = createRouter({ history: createMemoryHistory(),
  routeTree: createRootRoute({ component: () => e(RunLifecyclePane, { tab: 'exceptions', detail }) }) });
const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
createRoot(document.getElementById('root')).render(e(QueryClientProvider, { client }, e(RouterProvider, { router })));
`;
const question = (name: string, detail: object) => ({ id: name, run_id: "run", line_id: null, employee_id: name, employee_display_name: name,
  kind: "PRORATION", severity: "warn", amount_delta_won: null, summary_ko: "", linked_refs: [], detail, status: "OPEN", resolved_reason: null as string | null,
  carried_from_run_id: null, created_at: "2027-02-01T00:00:00Z" });
const days = { uncounted_days: [{ from: "2027-01-21", to: "2027-01-22", scheduled_minutes: 960 }] };

let h: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => { await loadCatalog("ko"); h = await startHarness("answer-selected", code); }, 60_000);
afterAll(async () => { await h?.close(); });

test("one press answers the sixty people picked on the run as shown, and no other question of it", async () => {
  const { page } = h;
  const people = Array.from({ length: 61 }, (_, n) => `Person ${n + 1}`);
  const rows = [...people.map(name => question(name, days)),
    { ...question("Bank account", {}), kind: "ACCOUNT_VERIFICATION" }, { ...question("Overtime", {}), kind: "OVERTIME_ALLOWANCE" },
    question("Corrected first", { attendance_holds: [{ entry_id: "e", work_date: "2027-01-21", from_minutes: 0, to_minutes: 60 }] })];
  const sent: unknown[] = [];
  let version = "first";
  await page.route("**/api/v1/payroll/runs/run/exceptions?*", route => {
    const limit = Number(new URL(route.request().url()).searchParams.get("limit"));
    return route.fulfill({ json: { decision_version: version, items: rows.slice(0, limit), total: rows.length, open: rows.filter(row => row.status === "OPEN").length, limit, offset: 0 } });
  });
  await page.route("**/api/v1/payroll/runs/run/exceptions/resolve", route => {
    const answer = route.request().postDataJSON();
    sent.push(answer);
    if (answer.expected_version !== version) return route.fulfill({ status: 409, json: { error: { code: "stale_version", message: "" } } });
    for (const row of rows) if (answer.exception_ids.includes(row.id)) Object.assign(row, { status: "CONFIRMED", resolved_reason: answer.reason });
    return route.fulfill({ json: { resolved: answer.exception_ids.length } });
  });
  await page.route("**/api/v1/payroll/runs/run/exceptions/*/resolve", route => { sent.push("one"); return route.abort(); });
  await page.goto(h.url);
  // Only days without a record share an answer: every other question keeps its own.
  const everyone = page.getByRole("checkbox", { name: t("payrollRun.exceptions.selectUnrecorded", { count: 61 }), exact: true });
  await expect(everyone).toBeVisible({ timeout: 15_000 });
  // The form that opens moves the questions: a press on its way in that frame answers none of them.
  const second = pressOnceDrawn(page.getByRole("button", { name: t("payrollRun.exceptions.confirm"), exact: true }).first(), t("payrollRun.exceptions.reason"));
  await everyone.check();
  await second;
  await expect(page.getByRole("checkbox")).toHaveCount(62);
  await page.getByRole("checkbox", { name: "Person 2", exact: true }).uncheck();
  await expect(everyone).not.toBeChecked();
  const confirm = page.getByRole("button", { name: t("payrollRun.exceptions.confirmSelected", { count: 60 }), exact: true });
  await expect(confirm).toBeEnabled();
  await expect(page.getByRole("button", { name: t("payrollRun.exceptions.holdSelected", { count: 60 }), exact: true })).toBeDisabled();
  await page.getByLabel(t("payrollRun.exceptions.reason")).fill(" Did not work ");
  // Somebody calculates the run again meanwhile: the press is refused, and the next one is about the run as read again.
  version = "second";
  await confirm.click();
  await expect(page.getByText(t("payrollRun.error.stale_version"))).toBeVisible();
  await expect(page.getByText("Did not work", { exact: true })).toHaveCount(0);
  await confirm.click();
  await expect(page.getByText("Did not work", { exact: true })).toHaveCount(60);
  const answer = { action: "CONFIRM", reason: "Did not work", exception_ids: people.filter(name => name !== "Person 2") };
  expect(sent).toEqual([{ ...answer, expected_version: "first" }, { ...answer, expected_version: "second" }]);
  // One question left has its own buttons.
  await expect(page.getByRole("checkbox")).toHaveCount(0);
}, 60_000);
