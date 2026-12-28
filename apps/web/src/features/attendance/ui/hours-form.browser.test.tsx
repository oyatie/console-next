// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect, type Route } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { chromium, holdDrawing, openBrowserTestPage, type Browser, type Page, dropRoutes } from "../../../lib/browser-test";
import { pickerTestServer } from "../../../ui/server-picker/browser-test";
import { dateText } from "../present";

const PERSON = "00000000-0000-4000-8000-000000000001";
const ENTRY = "00000000-0000-4000-8000-0000000000e1";
let server: Awaited<ReturnType<typeof pickerTestServer>>;
let browser: Browser;
let page: Page;
let url: string;
beforeAll(async () => {
  await loadCatalog("ko");
  // `?correct`: the day already holds 8h typed as hours; otherwise the day is empty.
  server = await pickerTestServer("attendance-hours-form", `
    import { createElement as h } from 'react';
    import { createRoot } from 'react-dom/client';
    import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
    import { loadCatalog } from '@console/i18n';
    import { HoursForm } from '/apps/web/src/features/attendance/ui/hours-form.tsx';
    import '/apps/web/src/app.css';
    await loadCatalog('ko');
    const entry = location.search.includes('correct')
      ? { id: '${ENTRY}', batch_id: 'b', kind: 'DECLARED', segments: [], declared: { plain: 480 }, source: 'MANUAL', evidence_kind: 'PAPER_SHEET', undone: false, created_at: '2026-10-06T12:00:00Z', created_by_name: 'Clerk' }
      : null;
    const done = (m) => { document.getElementById('done').textContent = m; };
    createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() },
      h(HoursForm, { entry, employeeId: '${PERSON}', name: 'Kim', date: '2026-10-06', onClose: () => {}, onDone: done }), h('output', { id: 'done' })));
  `);
  browser = await chromium.launch();
  page = await browser.newPage({ viewport: { width: 1280, height: 900 } });
  url = `http://localhost:${(server.httpServer!.address() as { port: number }).port}/attendance-hours-form`;
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

// The server classifies 10h on a 8h day as 8h regular and 2h overtime, and its receipt says so.
const buckets = { plain: 480, night: 0, overtime: 120, overtime_night: 0, holiday: 0, holiday_night: 0, holiday_overtime: 0, holiday_overtime_night: 0 };
const receipt = { batch_id: "b", saved: 1, unchanged: 0, closes: { blocking: 0, decision: 0 }, opens: { blocking: 0, decision: 0 }, adjusted: [{ employee_id: PERSON, work_date: "2026-10-06", kind: "SPLIT", minutes: 120 }, { employee_id: PERSON, work_date: "2026-10-06", kind: "BREAK_ADDED", minutes: 60 }] };
// The server's preview says what the save would approve in the saver's name: none when the saver may not approve for the person.
const figure = (approves: number | (() => number)) => (typeof approves === "function" ? approves() : approves);
async function serve(refusal?: string, { approves = 0 as number | (() => number), open = 0 } = {}) {
  const sent: { path: string; body: unknown }[] = [];
  await dropRoutes(page);
  await page.route("**/api/v1/**", (route) => route.fulfill({ status: 404, json: { code: "not_found" } }));
  await page.route("**/api/v1/attendance/entries/preview", (route: Route) => route.fulfill({ json: {
    cells: [{ employee_id: PERSON, work_date: "2026-10-06", status: refusal ? "REFUSED" : "OK", code: refusal, after: { date: "2026-10-06", plan: { kind: "WORK", holiday_work: false }, marks: [], planned_vs_actual: { buckets }, recognition: { excess_open: open } }, ...(figure(approves) ? { approves_minutes: figure(approves) } : {}) }],
    ok: 1, unchanged: 0, refused: 0, conflicts: 0, closes: { blocking: 0, decision: 0 }, opens: { blocking: 0, decision: 0 },
  } }));
  await page.route(/\/api\/v1\/attendance\/entries(\/[^/]+\/correct)?$/, (route: Route) => {
    sent.push({ path: new URL(route.request().url()).pathname, body: route.request().postDataJSON() });
    return route.fulfill({ json: receipt });
  });
  return sent;
}

const commit = (mode: "record" | "correct") => page.getByRole("button", { name: `${t("attendance.hours.noun")} ${t(`composer.verb.${mode}`)}`, exact: true });
async function fillEvidence() {
  await page.getByRole("radio", { name: t("attendanceRecords.evidence.WORK_OUTPUT"), exact: true }).locator("xpath=ancestor::label[1]").click();
}

const amount = () => page.getByRole("textbox", { name: new RegExp(`^${t("attendance.hours.line.label", { n: 1 })}`) });

test("an empty day saves its hours as a manual record, shows the server's split and names what it adjusted", async () => {
  const sent = await serve();
  await openBrowserTestPage(page, url, amount());
  await amount().fill("10h");
  // The preview moves 2h past the day's limit into overtime: the totals say so before the commit.
  await expect(page.getByText(t("attendance.hours.split"))).toBeVisible();
  await expect(commit("record")).toHaveAttribute("aria-disabled", "true");
  await fillEvidence();
  await commit("record").click();
  const date = dateText("2026-10-06");
  const on = t("attendance.hours.adjusted.whose", { name: "Kim", date });
  const adjusted = [t("attendance.hours.adjusted.split", { date: on, minutes: "2:00" }), t("attendance.hours.adjusted.break", { date: on, minutes: "1:00" })];
  await expect(page.locator("#done")).toHaveText([t("attendance.hours.done", { name: "Kim", date }), ...adjusted].join(" · "));
  expect(sent).toEqual([{ path: "/api/v1/attendance/entries", body: {
    cells: [{ employee_id: PERSON, work_date: "2026-10-06", value: "", hours: { plain: 600 } }], source: "MANUAL", evidence: { kind: "WORK_OUTPUT" },
  } }]);
}, 60_000);

test("a day's entry is corrected with its hours, a reason and the evidence", async () => {
  const sent = await serve();
  await openBrowserTestPage(page, `${url}?correct`, amount());
  await expect(amount()).toHaveValue("8h");
  await amount().fill("10h");
  await fillEvidence();
  // Once the preview has answered, the missing reason alone holds the commit.
  await expect(page.getByText(t("attendance.hours.split"))).toBeVisible();
  await commit("correct").focus();
  await expect(page.getByText(t("attendanceRecords.correct.needsReason"))).toBeVisible();
  await expect(commit("correct")).toHaveAttribute("aria-disabled", "true");
  await page.getByRole("textbox", { name: new RegExp(`^${t("attendanceRecords.correct.reason")}`) }).fill("Paper sheet read again");
  await commit("correct").click();
  await expect(page.locator("#done")).not.toBeEmpty();
  expect(sent).toEqual([{ path: `/api/v1/attendance/entries/${ENTRY}/correct`, body: {
    value: "", hours: { plain: 600 }, reason: "Paper sheet read again", evidence: { kind: "WORK_OUTPUT" },
  } }]);
});

test("the server's refusal of the lines is the commit's reason", async () => {
  await serve("declared_contradicts_plan");
  await openBrowserTestPage(page, url, amount());
  await amount().fill("8h");
  await page.getByRole("list", { name: t("attendance.hours.line.chips", { n: 1 }) }).getByRole("button", { name: t("attendance.hours.flag.holiday") }).click();
  await fillEvidence();
  await commit("record").focus();
  await expect(page.getByText(t("attendanceRecords.refusal.declared_contradicts_plan"))).toBeVisible();
  await expect(commit("record")).toHaveAttribute("aria-disabled", "true");
});

test("an approver is told before saving that the save approves the overtime still open", async () => {
  await serve(undefined, { approves: 120, open: 120 });
  await openBrowserTestPage(page, url, amount());
  await amount().fill("10h");
  await expect(page.getByText(t("attendance.hours.approves", { open: "2:00" }))).toBeVisible();
});

test("someone the preview gives no approval for, such as a person outside their scope, is not told of one", async () => {
  await serve(undefined, { approves: 0, open: 120 });
  await openBrowserTestPage(page, url, amount());
  await amount().fill("10h");
  await expect(page.getByText(t("attendance.hours.split"))).toBeVisible();
  await expect(page.getByText(t("attendance.hours.approves", { open: "2:00" }))).toHaveCount(0);
});

test("while a newer preview is on its way the totals and the approval line are marked pending and keep what they had", async () => {
  await serve(undefined, { approves: 120, open: 120 });
  let release!: () => void;
  const held = new Promise<void>((done) => { release = done; });
  let asks = 0;
  await page.route("**/api/v1/attendance/entries/preview", async (route) => {
    if (++asks > 1) await held;
    await route.fallback();
  });
  await openBrowserTestPage(page, url, amount());
  await amount().fill("10h");
  const split = page.getByText(t("attendance.hours.split"));
  await expect(split).toBeVisible();
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
  // Marked overtime, the line no longer differs from the old answer's overtime: the old answer must not decide the row.
  await page.getByRole("list", { name: t("attendance.hours.line.chips", { n: 1 }) }).getByRole("button", { name: t("attendance.hours.flag.overtime") }).click();
  await expect.poll(() => asks).toBe(2);
  await expect(page.locator('[aria-busy="true"]').getByText(t("attendance.hours.split"))).toBeVisible();
  await expect(page.locator('[aria-busy="true"]').getByText(t("attendance.hours.approves", { open: "2:00" }))).toBeVisible();
  release();
  await expect(page.locator('[aria-busy="true"]')).toHaveCount(0);
});

test("the save carries the approval it showed, and one refused as out of date shows the server's new figure", async () => {
  let approves = 120;
  const sent = await serve(undefined, { approves: () => approves, open: 120 });
  // The first save finds the figure out of date: the server would now approve three hours.
  let refusals = 1;
  await page.route(/\/api\/v1\/attendance\/entries$/, (route: Route) => {
    if (refusals-- <= 0) return route.fallback();
    sent.push({ path: "refused", body: route.request().postDataJSON() });
    approves = 180;
    return route.fulfill({ status: 409, json: { error: { code: "approval_changed", message: "changed" } } });
  });
  await openBrowserTestPage(page, url, amount());
  await amount().fill("10h");
  await expect(page.getByText(t("attendance.hours.approves", { open: "2:00" }))).toBeVisible();
  await fillEvidence();
  await commit("record").click();
  await expect(page.getByText(t("attendanceRecords.refusal.approval_changed"))).toBeVisible();
  await expect(page.getByText(t("attendance.hours.approves", { open: "3:00" }))).toBeVisible();
  await commit("record").click();
  await expect(page.locator("#done")).not.toBeEmpty();
  expect(sent.map((s) => (s.body as { cells: { approves_minutes?: number }[] }).cells[0]?.approves_minutes)).toEqual([120, 180]);
});

test("a correction by hours carries the approval it showed", async () => {
  const sent = await serve(undefined, { approves: 120, open: 120 });
  await openBrowserTestPage(page, `${url}?correct`, amount());
  await amount().fill("10h");
  await fillEvidence();
  await expect(page.getByText(t("attendance.hours.approves", { open: "2:00" }))).toBeVisible();
  await page.getByRole("textbox", { name: new RegExp(`^${t("attendanceRecords.correct.reason")}`) }).fill("Paper sheet read again");
  await commit("correct").click();
  await expect(page.locator("#done")).not.toBeEmpty();
  expect(sent).toEqual([{ path: `/api/v1/attendance/entries/${ENTRY}/correct`, body: expect.objectContaining({ hours: { plain: 600 }, approves_minutes: 120 }) }]);
});

test("hours typed while the preview's answer waits to be drawn are the hours sent", async () => {
  const sent = await serve();
  let answer!: () => void;
  const asked = new Promise<void>((done) => { answer = done; });
  await page.route("**/api/v1/attendance/entries/preview", async (route) => { await asked; await route.fallback(); });
  const hold = await holdDrawing(page);
  const answered = page.waitForResponse("**/api/v1/attendance/entries/preview");
  await openBrowserTestPage(page, `${url}?correct`, amount());
  await hold(true);
  answer();
  await (await answered).finished();
  await amount().fill("10h");
  await hold(false);
  await expect(amount()).toHaveValue("10h");
  await fillEvidence();
  await page.getByRole("textbox", { name: new RegExp(`^${t("attendanceRecords.correct.reason")}`) }).fill("Paper sheet read again");
  await commit("correct").click();
  await expect(page.locator("#done")).not.toBeEmpty();
  expect(sent).toMatchObject([{ body: { hours: { plain: 600 } } }]);
});
