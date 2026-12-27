// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { chromium, openBrowserTestPage, type Browser, type Page, dropRoutes } from "../../../lib/browser-test";
import { pickerTestServer } from "../../../ui/server-picker/browser-test";
import type { OvertimeDay, OvertimeDaysInput, OvertimeDaysReceipt } from "../api";

const days: OvertimeDay[] = [1, 2, 3].map(n => ({
  employee_id: `00000000-0000-4000-8000-00000000000${n}`, work_date: `2026-10-0${n + 4}`,
  entry_id: `00000000-0000-4000-8000-0000000000e${n}`, minutes: 40 * n,
}));
let server: Awaited<ReturnType<typeof pickerTestServer>>;
let browser: Browser;
let page: Page;
let url: string;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await pickerTestServer("attendance-overtime-press", `
    import { createElement as h } from 'react';
    import { createRoot } from 'react-dom/client';
    import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
    import { loadCatalog } from '@console/i18n';
    import { OvertimePress, OvertimeTold } from '/apps/web/src/features/attendance/ui/overtime-press.tsx';
    import { useOvertimePress } from '/apps/web/src/features/attendance/ui/use-overtime-press.ts';
    import '/apps/web/src/app.css';
    await loadCatalog('ko');
    function Screen() {
      const press = useOvertimePress();
      return h('main', { id: 'ready' }, h(OvertimeTold, { press }), h(OvertimePress, { press, days: ${JSON.stringify(days)} }));
    }
    createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() }, h(Screen)));
  `);
  browser = await chromium.launch();
  page = await browser.newPage({ viewport: { width: 1280, height: 900 } });
  url = `http://localhost:${(server.httpServer!.address() as { port: number }).port}/attendance-overtime-press`;
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

async function serve(answer: (body: OvertimeDaysInput) => { status: number; json: unknown }) {
  const sent: OvertimeDaysInput[] = [];
  await dropRoutes(page);
  await page.route("**/api/v1/**", route => route.fulfill({ status: 404, json: { code: "not_found" } }));
  await page.route("**/api/v1/access/me", route => route.fulfill({ json: { is_ops: false, entries: [{ grant_id: "grant", domain: "attendance", level: "approve", enforcement: "ENFORCED", scope: { kind: "TENANT" } }] } }));
  await page.route("**/api/v1/attendance/overtime-decisions", route => {
    const body = route.request().postDataJSON() as OvertimeDaysInput;
    sent.push(body);
    return route.fulfill(answer(body));
  });
  await openBrowserTestPage(page, url, page.locator("#ready"));
  return sent;
}
const amount = (count: number, minutes: string) => t("attendance.overtime.press.amount", { count, minutes });
const approve = () => page.getByRole("button", { name: t("attendance.overtime.press.POST_APPROVED", { amount: amount(3, "4:00") }), exact: true });
const undo = () => page.getByRole("button", { name: t("attendance.overtime.press.undo.last"), exact: true });

test("one press approves the chosen days, names those left out, and its undo takes back only what it approved", async () => {
  const left = { employee_id: days[1]!.employee_id, work_date: days[1]!.work_date, reason: "CHANGED" };
  const sent = await serve(body => ({ status: 200, json: (body.undo
    ? { days: 2, minutes: 160, left_out: [] }
    : { days: 2, minutes: 160, left_out: [left] }) satisfies OvertimeDaysReceipt }));
  await approve().click();
  const text = page.getByRole("status");
  await expect(text).toHaveText(`${t("attendance.overtime.press.done.POST_APPROVED", { amount: amount(2, "2:40") })} · ${t("attendance.overtime.press.leftOut.CHANGED", { count: 1 })}`);
  await undo().click();
  await expect(text).toHaveText(t("attendance.overtime.press.done.undo.POST_APPROVED", { amount: amount(2, "2:40") }));
  await expect(undo()).toHaveCount(0);
  await expect.poll(() => sent).toEqual([{ action: "POST_APPROVED", days }, { action: "POST_APPROVED", undo: true, days: [days[0], days[2]] }]);
});

test("nothing was decided: the reason stands there and there is nothing to undo", async () => {
  const left_out = days.map(({ employee_id, work_date }) => ({ employee_id, work_date, reason: "MONTH_CLOSED" }));
  await serve(() => ({ status: 200, json: { days: 0, minutes: 0, left_out } }));
  await approve().click();
  await expect(page.getByRole("status")).toHaveText(t("attendance.overtime.press.leftOut.MONTH_CLOSED", { count: 3 }));
  await expect(undo()).toHaveCount(0);
});
