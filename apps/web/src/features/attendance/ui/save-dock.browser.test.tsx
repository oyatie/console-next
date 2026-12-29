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
  // One draft of typed hours, 8h+2, on an empty day, in the table's own store of drafts.
  server = await pickerTestServer("attendance-save-dock", `
    import { createElement as h, useEffect, useState } from 'react';
    import { createRoot } from 'react-dom/client';
    import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
    import { loadCatalog } from '@console/i18n';
    import { SaveDock } from '/apps/web/src/features/attendance/ui/save-dock.tsx';
    import { useDrafts } from '/apps/web/src/features/attendance/ui/use-drafts.ts';
    import '/apps/web/src/app.css';
    await loadCatalog('ko');
    const rows = [{ employee_id: '${PERSON}', name: 'Kim' }];
    function Demo() {
      const store = useDrafts('2026-10::', rows);
      const [done, setDone] = useState('');
      window.type = (date, value) => store.put('${PERSON}|' + date, value === null ? null : { value, base: null });
      useEffect(() => window.type('2026-10-06', '8h+2'), []);
      return h('div', null,
        h(SaveDock, { drafts: store.drafts, rows, kindOf: () => 'WORK', month: '2026-10', onClose: () => {}, onSaved: (_, sent) => { store.saved(sent); setDone('saved'); }, onFocusCell: () => {} }),
        h('output', { id: 'done' }, done), h('output', { id: 'drafts' }, Object.entries(store.drafts).map(([key, d]) => key.slice(-5) + ' ' + d.value).join(', ')));
    }
    createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() }, h(Demo)));
  `);
  browser = await chromium.launch();
  page = await browser.newPage({ viewport: { width: 1280, height: 900 } });
  url = `http://localhost:${(server.httpServer!.address() as { port: number }).port}/attendance-save-dock`;
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

const receipt = { batch_id: "b", saved: 1, unchanged: 0, closes: { blocking: 0, decision: 0 }, opens: { blocking: 0, decision: 0 }, adjusted: [] };
/** Hours entry is released; the preview gives `approves()`; the first `refusals` saves are refused with `code`, once `held` is over. */
async function serve(approves: () => number, refusals = 0, { status = 409, code = "approval_changed", held }: { status?: number; code?: string; held?: Promise<void> } = {}) {
  const sent: { cells: { approves_minutes?: number }[] }[] = [];
  await dropRoutes(page);
  await page.route("**/api/v1/**", (route) => route.fulfill({ status: 404, json: { code: "not_found" } }));
  await page.route("**/api/v1/release-toggles", (route) => route.fulfill({ json: { enabled: ["attendance-declared-hours"] } }));
  await page.route("**/api/v1/attendance/entries/preview", (route: Route) => route.fulfill({ json: {
    cells: [{ employee_id: PERSON, work_date: "2026-10-06", status: "OK", ...(approves() ? { approves_minutes: approves() } : {}) }],
    ok: 1, unchanged: 0, refused: 0, conflicts: 0, closes: { blocking: 0, decision: 0 }, opens: { blocking: 0, decision: 0 },
  } }));
  await page.route(/\/api\/v1\/attendance\/entries$/, async (route: Route) => {
    sent.push(route.request().postDataJSON());
    await held;
    if (refusals-- > 0) return route.fulfill({ status, json: { error: { code, message: "refused" } } });
    return route.fulfill({ json: receipt });
  });
  return sent;
}

const commit = (count = 1) => page.getByRole("button", { name: t("attendanceRecords.save.commit", { count }), exact: true });
const evidence = () => page.getByRole("radio", { name: t("attendanceRecords.evidence.WORK_OUTPUT"), exact: true }).locator("xpath=ancestor::label[1]");

test("the dock says what the save approves and the save carries that figure", async () => {
  const sent = await serve(() => 120);
  await openBrowserTestPage(page, url, evidence());
  await expect(page.getByText(t("attendance.hours.approves", { open: "2:00" }))).toBeVisible();
  await evidence().click();
  await commit().click();
  await expect(page.locator("#done")).toHaveText("saved");
  expect(sent.map((b) => b.cells[0]?.approves_minutes)).toEqual([120]);
  await expect(page.locator("#drafts")).toBeEmpty();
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

test("hours typed while a save is on its way stay as drafts, in a new day and in the one that was sent", async () => {
  const answer = Promise.withResolvers<void>();
  const sent = await serve(() => 0, 0, { held: answer.promise });
  await openBrowserTestPage(page, url, evidence());
  await evidence().click();
  await commit().click();
  await expect.poll(() => sent.length).toBe(1);
  await page.evaluate(() => {
    const { type } = window as unknown as { type: (date: string, value: string) => void };
    type("2026-10-06", "7h");
    type("2026-10-07", "9h");
  });
  answer.resolve();
  await expect(page.locator("#done")).toHaveText("saved");
  await expect(page.locator("#drafts")).toHaveText("10-06 7h, 10-07 9h");
});

/** Each save is refused by the next of `values`, saved by a colleague on `days` meanwhile; then saves succeed. */
async function colleague(values: string[], days = values.map(() => "2026-10-06")) {
  const sent = await serve(() => 0);
  const saved = (id: string) => ({ id, kind: "WORKED", segments: [], declared: { plain: 420 }, evidence_kind: "WORK_OUTPUT", created_by_name: "Lee", created_at: "2026-10-06T09:00:00Z" });
  await page.route(/\/api\/v1\/attendance\/entries$/, (route) => {
    const id = values.shift(), work_date = days.shift();
    if (!id) return route.fallback();
    sent.push(route.request().postDataJSON());
    return route.fulfill({ status: 409, json: { error: { code: "entry_conflict", message: "conflict", details: { conflicts: [{ employee_id: PERSON, work_date, current: saved(id), mine: "8h+2" }] } } } });
  });
  await openBrowserTestPage(page, url, evidence());
  await evidence().click();
  await commit().click();
  await expect(theirs()).toBeVisible();
  return sent;
}
const theirs = () => page.getByRole("radio", { name: t("uiConflict.useTheirs"), exact: true });
const mine = () => page.getByRole("radio", { name: t("uiConflict.keepMine"), exact: true });
const choose = (radio: ReturnType<typeof mine>) => radio.locator("xpath=ancestor::label[1]").click();
const type = (date: string, value: string | null) => page.evaluate(([d, v]) => (window as unknown as { type: (date: string, value: string | null) => void }).type(d!, v!), [date, value]);
const LEE = "00000000-0000-4000-8000-00000000e001", PARK = "00000000-0000-4000-8000-00000000e002";

test("hours typed over a day after its saved value was preferred are sent, not dropped", async () => {
  const sent = await colleague([LEE]);
  await choose(theirs());
  await expect(page.getByRole("button", { name: t("attendanceRecords.save.commit", { count: 0 }), exact: true })).toHaveAttribute("aria-disabled", "true");
  await type("2026-10-06", "9h");
  await expect(mine()).toBeChecked();
  // The same hours as before the choice are typed on purpose too.
  await choose(theirs());
  await type("2026-10-06", "9h");
  await expect(mine()).toBeChecked();
  await commit().click();
  await expect(page.locator("#done")).toHaveText("saved");
  expect(sent[1]?.cells).toMatchObject([{ value: "9h", base_entry_id: LEE }]);
  await expect(page.locator("#drafts")).toBeEmpty();
}, 60_000);

test("a second colleague's value asks for a choice of its own", async () => {
  const sent = await colleague([LEE, PARK]);
  await choose(mine());
  await commit().click();
  await expect.poll(() => sent.length).toBe(2);
  await expect(mine()).not.toBeChecked();
  await expect(commit()).toHaveAttribute("aria-disabled", "true");
  await choose(mine());
  await commit().click();
  await expect(page.locator("#done")).toHaveText("saved");
  expect(sent[2]?.cells).toMatchObject([{ value: "8h+2", base_entry_id: PARK }]);
}, 60_000);

test("a day whose typed hours are taken out again no longer waits for a choice", async () => {
  await colleague([LEE]);
  await type("2026-10-07", "8h");
  await expect(commit()).toHaveCount(0);
  await type("2026-10-06", null);
  await expect(theirs()).toHaveCount(0);
  await expect(commit()).toBeEnabled();
}, 60_000);

test("a conflict on another day leaves what was decided about the first one", async () => {
  const sent = await colleague([LEE, PARK], ["2026-10-06", "2026-10-07"]);
  await type("2026-10-07", "8h");
  await choose(mine());
  await commit(2).click();
  await expect(mine()).toHaveCount(2);
  await expect(mine().first()).toBeChecked();
  await choose(mine().last());
  await commit(2).click();
  await expect(page.locator("#done")).toHaveText("saved");
  expect(sent[2]?.cells).toMatchObject([{ value: "8h+2", base_entry_id: LEE }, { value: "8h", base_entry_id: PARK }]);
}, 60_000);
