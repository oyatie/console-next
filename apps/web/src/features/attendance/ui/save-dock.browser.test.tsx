// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect, type Route } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { chromium, openBrowserTestPage, type Browser, type Page, dropRoutes } from "../../../lib/browser-test";
import { pickerTestServer } from "../../../ui/server-picker/browser-test";

const PERSON = "00000000-0000-4000-8000-000000000001";
let server: Awaited<ReturnType<typeof pickerTestServer>>;
let browser: Browser;
let page: Page;
let url: string;
beforeAll(async () => {
  await loadCatalog("ko");
  // One draft of typed hours, 8h+2, on an empty day.
  server = await pickerTestServer("attendance-save-dock", `
    import { createElement as h } from 'react';
    import { createRoot } from 'react-dom/client';
    import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
    import { loadCatalog } from '@console/i18n';
    import { SaveDock } from '/apps/web/src/features/attendance/ui/save-dock.tsx';
    import '/apps/web/src/app.css';
    await loadCatalog('ko');
    const saved = () => { document.getElementById('done').textContent = 'saved'; };
    createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() },
      h(SaveDock, { drafts: { '${PERSON}|2026-10-06': { value: '8h+2', base: null } }, rows: [{ employee_id: '${PERSON}', name: 'Kim' }], kindOf: () => 'WORK', month: '2026-10', onClose: () => {}, onSaved: saved, onFocusCell: () => {} }), h('output', { id: 'done' })));
  `);
  browser = await chromium.launch();
  page = await browser.newPage({ viewport: { width: 1280, height: 900 } });
  url = `http://localhost:${(server.httpServer!.address() as { port: number }).port}/attendance-save-dock`;
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

const receipt = { batch_id: "b", saved: 1, unchanged: 0, closes: { blocking: 0, decision: 0 }, opens: { blocking: 0, decision: 0 }, adjusted: [] };
/** Hours entry is released; the preview gives `approves()`; the first `refusals` saves are refused with `code`. */
async function serve(approves: () => number, refusals = 0, { status, code } = { status: 409, code: "approval_changed" }) {
  const sent: { cells: { approves_minutes?: number }[] }[] = [];
  await dropRoutes(page);
  await page.route("**/api/v1/**", (route) => route.fulfill({ status: 404, json: { code: "not_found" } }));
  await page.route("**/api/v1/release-toggles", (route) => route.fulfill({ json: { enabled: ["attendance-declared-hours"] } }));
  await page.route("**/api/v1/attendance/entries/preview", (route: Route) => route.fulfill({ json: {
    cells: [{ employee_id: PERSON, work_date: "2026-10-06", status: "OK", ...(approves() ? { approves_minutes: approves() } : {}) }],
    ok: 1, unchanged: 0, refused: 0, conflicts: 0, closes: { blocking: 0, decision: 0 }, opens: { blocking: 0, decision: 0 },
  } }));
  await page.route(/\/api\/v1\/attendance\/entries$/, (route: Route) => {
    sent.push(route.request().postDataJSON());
    if (refusals-- > 0) return route.fulfill({ status, json: { error: { code, message: "refused" } } });
    return route.fulfill({ json: receipt });
  });
  return sent;
}

const commit = () => page.getByRole("button", { name: t("attendanceRecords.save.commit", { count: 1 }), exact: true });
const evidence = () => page.getByRole("radio", { name: t("attendanceRecords.evidence.WORK_OUTPUT"), exact: true }).locator("xpath=ancestor::label[1]");

test("the dock says what the save approves and the save carries that figure", async () => {
  const sent = await serve(() => 120);
  await openBrowserTestPage(page, url, evidence());
  await expect(page.getByText(t("attendance.hours.approves", { open: "2:00" }))).toBeVisible();
  await evidence().click();
  await commit().click();
  await expect(page.locator("#done")).toHaveText("saved");
  expect(sent.map((b) => b.cells[0]?.approves_minutes)).toEqual([120]);
}, 60_000);

test("a save the preview gives no approval for, as for a person outside the saver's scope, shows no line and sends none", async () => {
  const sent = await serve(() => 0);
  await openBrowserTestPage(page, url, evidence());
  await evidence().click();
  await expect(commit()).not.toHaveAttribute("aria-disabled", "true");
  await expect(page.getByText(t("attendance.hours.approves", { open: "2:00" }).split("2:00")[0] ?? "", { exact: false })).toHaveCount(0);
  await commit().click();
  await expect(page.locator("#done")).toHaveText("saved");
  expect(sent.map((b) => b.cells[0]?.approves_minutes)).toEqual([undefined]);
});

test("a save refused as out of date shows the server's new figure and carries it the next time", async () => {
  let approves = 120;
  const sent = await serve(() => approves, 1);
  await openBrowserTestPage(page, url, evidence());
  await expect(page.getByText(t("attendance.hours.approves", { open: "2:00" }))).toBeVisible();
  await evidence().click();
  approves = 180;
  await commit().click();
  await expect(page.getByText(t("attendanceRecords.refusal.approval_changed"))).toBeVisible();
  await expect(page.getByText(t("attendance.hours.approves", { open: "3:00" }))).toBeVisible();
  await commit().click();
  await expect(page.locator("#done")).toHaveText("saved");
  expect(sent.map((b) => b.cells[0]?.approves_minutes)).toEqual([120, 180]);
});

test("a save refused because the month is being worked on says so, keeps the typed hours and can be sent again", async () => {
  const sent = await serve(() => 0, 1, { status: 503, code: "payroll_busy" });
  await openBrowserTestPage(page, url, evidence());
  await evidence().click();
  await commit().click();
  await expect(page.getByText(t("common.failed.code.payroll_busy"))).toBeVisible();
  await expect(page.locator("#done")).toHaveText("");
  await commit().click();
  await expect(page.locator("#done")).toHaveText("saved");
  expect(sent).toHaveLength(2);
  expect(sent[1]).toEqual(sent[0]);
});
