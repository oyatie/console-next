// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect, type Route } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtMinutes } from "@console/i18n/format";
import { commitLabel } from "../../../ui/composer/actions";
import { chromium, openBrowserTestPage, type Browser, type Page, dropRoutes } from "../../../lib/browser-test";
import { pickerTestServer } from "../../../ui/server-picker/browser-test";

const PERSON = "00000000-0000-4000-8000-000000000001";
const ENTRY = "00000000-0000-4000-8000-0000000000e1";
let server: Awaited<ReturnType<typeof pickerTestServer>>;
let browser: Browser;
let page: Page;
let url: string;
beforeAll(async () => {
  await loadCatalog("ko");
  // The day holds 9-18 as clock times; the form corrects it. With `?record` the pane opens on a day only clocked.
  server = await pickerTestServer("attendance-entry-form", `
    import { createElement as h } from 'react';
    import { createRoot } from 'react-dom/client';
    import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
    import { loadCatalog } from '@console/i18n';
    import { EntryForm } from '/apps/web/src/features/attendance/ui/entry-form.tsx';
    import { DayOpenPaneBody } from '/apps/web/src/features/attendance/ui/day-console-rail.tsx';
    import '/apps/web/src/app.css';
    await loadCatalog('ko');
    const entry = { id: '${ENTRY}', batch_id: 'b', kind: 'TIMES', segments: [{ start: 540, end: 1080 }], source: 'MANUAL', evidence_kind: 'PAPER_SHEET', undone: false, created_at: '2026-10-06T12:00:00Z', created_by_name: 'Clerk' };
    const done = (m) => { document.getElementById('done').textContent = m; };
    createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() },
      location.search === '?record' ? h(DayOpenPaneBody, { employeeId: '${PERSON}', date: '2026-10-06', own: false, mode: 'record', onModeChange: () => {}, onClose: () => {}, onSetNote: done })
      : h(EntryForm, { mode: 'correct', entry, counted: { scheduled_minutes: 480, actual_worked_minutes: 480, overtime_minutes: 0, night_minutes: 60, holiday_minutes: 0, variance_minutes: 0, source_provenance: 'MANUAL' }, employeeId: '${PERSON}', name: 'Kim', date: '2026-10-06', planKind: 'WORK', onClose: () => done('closed'), onDone: done }), h('output', { id: 'done' })));
  `);
  browser = await chromium.launch();
  page = await browser.newPage({ viewport: { width: 1280, height: 900 } });
  url = `http://localhost:${(server.httpServer!.address() as { port: number }).port}/attendance-entry-form`;
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

const receipt = { batch_id: "b", saved: 1, unchanged: 0, closes: { blocking: 0, decision: 0 }, opens: { blocking: 0, decision: 0 }, adjusted: [] };
/** Hours entry is released; the preview gives `approves()`; the first `refusals` corrections find it out of date. */
async function serve(approves: () => number, refusals = 0) {
  const sent: unknown[] = [];
  await dropRoutes(page);
  await page.route("**/api/v1/**", (route) => route.fulfill({ status: 404, json: { code: "not_found" } }));
  await page.route("**/api/v1/release-toggles", (route) => route.fulfill({ json: { enabled: ["attendance-declared-hours"] } }));
  await page.route("**/api/v1/attendance/entries/preview", (route: Route) => route.fulfill({ json: {
    cells: [{ employee_id: PERSON, work_date: "2026-10-06", status: "OK", after: { date: "2026-10-06", plan: { kind: "WORK", holiday_work: false }, marks: [], recognition: { excess_open: approves() } }, ...(approves() ? { approves_minutes: approves() } : {}) }],
    ok: 1, unchanged: 0, refused: 0, conflicts: 0, closes: { blocking: 0, decision: 0 }, opens: { blocking: 0, decision: 0 },
  } }));
  await page.route(`**/api/v1/attendance/entries/${ENTRY}/correct`, (route: Route) => {
    sent.push(route.request().postDataJSON());
    if (refusals-- > 0) return route.fulfill({ status: 409, json: { error: { code: "approval_changed", message: "changed" } } });
    return route.fulfill({ json: receipt });
  });
  return sent;
}

const after = () => page.getByRole("textbox", { name: new RegExp(`^${t("attendanceRecords.correct.after")}`) });
const commit = () => page.getByRole("button", { name: t("attendanceRecords.correct.commit"), exact: true });
async function fillReasonAndEvidence() {
  await page.getByRole("textbox", { name: new RegExp(`^${t("attendanceRecords.correct.reason")}`) }).fill("Paper sheet read again");
  await page.getByRole("radio", { name: t("attendanceRecords.evidence.WORK_OUTPUT"), exact: true }).locator("xpath=ancestor::label[1]").click();
}

test("hours typed as a correction say what the save approves, and the correction carries that figure", async () => {
  const sent = await serve(() => 180);
  await openBrowserTestPage(page, url, after());
  await after().fill("8h+3");
  await expect(page.getByText(t("attendance.hours.approves", { open: "3:00" }))).toBeVisible();
  await fillReasonAndEvidence();
  await commit().click();
  await expect(page.locator("#done")).not.toBeEmpty();
  expect(sent).toEqual([expect.objectContaining({ value: "8h+3", approves_minutes: 180 })]);
}, 60_000);

test("a correction the preview gives no approval for, as for a person outside the saver's scope, shows no line and sends none", async () => {
  const sent = await serve(() => 0);
  await openBrowserTestPage(page, url, after());
  await after().fill("8h+3");
  await fillReasonAndEvidence();
  await expect(commit()).not.toHaveAttribute("aria-disabled", "true");
  await expect(page.getByText(t("attendance.hours.approves", { open: "3:00" }).split("3:00")[0] ?? "", { exact: false })).toHaveCount(0);
  await commit().click();
  await expect(page.locator("#done")).not.toBeEmpty();
  expect(sent).toHaveLength(1);
  expect((sent[0] as { approves_minutes?: number }).approves_minutes).toBeUndefined();
});

test("a correction shows what it changes in the hours counted for the day, however its clock times look", async () => {
  await serve(() => 0);
  const counted = (night: number) => ({ scheduled_minutes: 480, actual_worked_minutes: 480, overtime_minutes: 0, night_minutes: night, holiday_minutes: 0, variance_minutes: 0, source_provenance: "MANUAL" });
  await page.route("**/api/v1/attendance/entries/preview", (route: Route) => {
    const { cells: [cell] } = route.request().postDataJSON() as { cells: { value: string }[] };
    const night = cell!.value === "9-18/60" ? 60 : 30;
    return route.fulfill({ json: {
      cells: [{ employee_id: PERSON, work_date: "2026-10-06", status: "OK", after: { date: "2026-10-06", plan: { kind: "WORK", holiday_work: false }, marks: [], recognition: {}, planned_vs_actual: counted(night) } }],
      ok: 1, unchanged: 0, refused: 0, conflicts: 0, closes: { blocking: 0, decision: 0 }, opens: { blocking: 0, decision: 0 },
    } });
  });
  await openBrowserTestPage(page, url, after());
  const lower = page.getByText(t("attendanceRecords.correct.lowerNeedsEvidence"));
  // The form opens with the day's own times; as long as they stand, there is nothing to correct.
  await expect(after()).toHaveValue("09:00-18:00");
  await expect(commit()).toHaveAttribute("aria-disabled", "true");
  await after().fill("9-18/120");
  await expect(page.getByText(`${t("attendance.hours.bucket.night")} 1:00 → 0:30`)).toBeVisible();
  await expect(lower).toBeVisible();
  // The planned hour of break typed out is the same day.
  await after().fill("9-18/60");
  await expect(lower).toHaveCount(0);
  await fillReasonAndEvidence();
  await expect(commit()).not.toHaveAttribute("aria-disabled", "true");
  await expect(lower).toHaveCount(0);
});

test("a correction refused as out of date shows the server's new figure and carries it the next time", async () => {
  let approves = 180;
  const sent = await serve(() => approves, 1);
  await openBrowserTestPage(page, url, after());
  await after().fill("8h+3");
  await expect(page.getByText(t("attendance.hours.approves", { open: "3:00" }))).toBeVisible();
  await fillReasonAndEvidence();
  approves = 240;
  await commit().click();
  await expect(page.getByText(t("attendanceRecords.refusal.approval_changed"))).toBeVisible();
  await expect(page.getByText(t("attendance.hours.approves", { open: "4:00" }))).toBeVisible();
  await commit().click();
  await expect(page.locator("#done")).not.toBeEmpty();
  expect((sent as { approves_minutes?: number }[]).map((b) => b.approves_minutes)).toEqual([180, 240]);
});

test("a day that was only clocked opens on recording it, with its clock times above the field, and needs no reason", async () => {
  await serve(() => 180);
  const sent: unknown[] = [];
  await page.route("**/api/v1/attendance/people/*/month**", (route) => route.fulfill({ json: {
    employee_id: PERSON, name: "Kim", month: "2026-10", month_state: { state: "OPEN" }, history: [],
    days: [{ date: "2026-10-06", plan: { kind: "WORK", holiday_work: false }, marks: ["NO_RECORD"], recognition: {}, clock: { in_minutes: 480, out_minutes: 1260, clocked_minutes: 780 } }],
  } }));
  await page.route("**/api/v1/attendance/entries", (route: Route) => {
    sent.push(route.request().postDataJSON());
    return route.fulfill({ json: receipt });
  });
  const value = page.getByRole("textbox", { name: new RegExp(`^${t("attendanceRecords.day.recorded")}`) });
  await openBrowserTestPage(page, `${url}?record`, value);
  await expect(page.getByText(`08:00–21:00 · ${t("attendance.overtime.inclBreaks", { time: fmtMinutes(780) })}`, { exact: true })).toBeVisible();
  await expect(value).toHaveValue("");
  await expect(page.getByRole("textbox")).toHaveCount(1);
  await value.fill("8-21");
  await page.getByRole("radio", { name: t("attendanceRecords.evidence.WORK_OUTPUT"), exact: true }).locator("xpath=ancestor::label[1]").click();
  await page.getByRole("button", { name: commitLabel({ kind: "attendanceHours", mode: "record" }), exact: true }).click();
  await expect(page.locator("#done")).not.toBeEmpty();
  expect(sent).toEqual([expect.objectContaining({ source: "MANUAL", cells: [{ employee_id: PERSON, work_date: "2026-10-06", value: "8-21", approves_minutes: 180 }] })]);
});

test("holding Enter on the dock's X, or Escape, warns of unsaved input without leaving; a second press leaves", async () => {
  await serve(() => 0);
  for (const key of ["Enter", "Escape"]) {
    await openBrowserTestPage(page, url, after());
    await page.getByRole("textbox", { name: new RegExp(`^${t("attendanceRecords.correct.reason")}`) }).fill("Paper sheet read again");
    if (key === "Enter") await page.getByRole("button", { name: t("uiSheet.close"), exact: true }).focus();
    // Pressed again while down is what a held key sends.
    for (let i = 0; i < 4; i++) await page.keyboard.down(key);
    await page.keyboard.up(key);
    await expect(page.getByText(t("composer.unsaved"), { exact: true })).toBeVisible();
    await expect(page.locator("#done")).toHaveText("");
    await page.keyboard.press(key);
    await expect(page.locator("#done")).toHaveText("closed");
  }
});
