// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate, fmtDateTime } from "@console/i18n/format";
import { dropRoutes, selectTrigger, startHarness } from "../../../lib/browser-test";

const NOW = "2026-12-28T05:05:00Z"; // 14:05 in Seoul
const TOMORROW = "2026-12-29T05:05:00Z";
const LATER = "2026-12-30T03:00:00Z";
const code = `
import { createElement as e } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createRootRoute, createRouter, RouterProvider } from '@tanstack/react-router';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { PolicyEditSheet } from '/apps/web/src/features/settings/ui/policy-edit-sheet.tsx';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => ({ id: 'signed-by-this-key' }), create: async () => null } });
await loadCatalog('ko');
const query = new URLSearchParams(location.search);
const hour = query.has('hour');
const entry = query.has('overtime') ? { key: 'attendance.overtime_recognition', value: 'recorded', until_confirmed: 'recorded', version: 'code_default', scheduled: [],
  kind: { type: 'code', allowed: ['approval', 'recorded'] } } : { key: hour ? 'access_log_review.off_hours.start_hour' : 'auth.idle_timeout_minutes', value: hour ? 20 : 30, version: 'code_default',
  scheduled: query.has('planned') || query.has('later') ? [{ id: 'planned', scope_entity_id: null, value: 60, effective_from: query.has('later') ? '${LATER}' : '2026-12-29T03:00:00Z', set_by_name: 'Colleague' }] : [],
  kind: { type: 'int', unit: hour ? 'hours' : 'minutes', hour_of_day: hour || undefined, min: hour ? 0 : 5, max: hour ? 23 : 60 } };
const root = createRootRoute({ component: () => e(PolicyEditSheet, { entry, onSaved: saved => { document.title = 'closed ' + saved.id; }, onClose: () => {} }) });
const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
createRoot(document.getElementById('root')).render(e(QueryClientProvider, { client }, e(RouterProvider, { router: createRouter({ routeTree: root }) })));
`;

let h: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => {
  await loadCatalog("ko");
  h = await startHarness("policy-edit-sheet", code);
  h.page.setDefaultTimeout(10_000); // a press that finds nothing says so before the test's own time is up
  await h.page.clock.setFixedTime(new Date(NOW));
}, 60_000);
afterAll(async () => { await h?.close(); });

/** A company after go-live: a loosening starts a day later, on that day as early as it may, and a day before is refused. */
async function serve(query = "", plan: { ends?: object[]; worker_consent?: boolean; lost?: "APPLIED" | "REFUSED"; late?: boolean } = {}) {
  const { page } = h;
  const sent: { plans: Record<string, unknown>[]; bindings: Record<string, unknown>[]; changes: Record<string, unknown>[]; keys: string[] } = { plans: [], bindings: [], changes: [], keys: [] };
  await dropRoutes(page);
  await page.route("**/api/v1/**", route => {
    const url = new URL(route.request().url());
    if (url.pathname.endsWith("/access/me")) return route.fulfill({ json: { phase: "OPERATING", is_ops: true, entries: [] } });
    if (url.pathname.endsWith("/reason-codes")) return route.fulfill({ json: { domain: "settings_change", items: [
      { code: "POLICY_REVIEW", system: true, active: true, requires_note: false, involuntary: false, notice_required: false, label_ko: null, label_en: null }] } });
    if (url.pathname.endsWith("/step-up/start")) {
      sent.bindings.push(route.request().postDataJSON().binding);
      return route.fulfill({ json: { ceremony_id: "ceremony", challenge: { publicKey: { challenge: "c" } } } });
    }
    if (url.pathname.endsWith(`/requests/${sent.keys[0]}`)) return route.fulfill({ json: { id: "command", state: plan.lost, command: "POST /api/v1/settings/{key}", idempotency_key: sent.keys[0], masked: false } });
    if (url.pathname.endsWith("/history")) return route.fulfill({ json: { items: [
      { id: "earlier", command_id: "another", value: 60, effective_from: TOMORROW, direction: "loosen" }, { id: "id", command_id: "command", value: 60, effective_from: TOMORROW, direction: "loosen" }] } });
    if (!url.pathname.includes("/settings/")) return route.fulfill({ json: { items: [] } });
    const body = route.request().postDataJSON() as { value: number; effective_from?: string };
    const start = body.effective_from && body.effective_from !== "2026-12-29T00:00:00+09:00" ? body.effective_from : TOMORROW;
    if (url.searchParams.get("dry_run")) {
      sent.plans.push(body);
      if (Date.parse(start) < Date.parse(NOW)) return route.fulfill({ status: 422, json: { error: { code: "setting_backdated", message: "", details: { earliest_effective_from: TOMORROW } } } });
      return route.fulfill({ json: { key: "k", scope_entity_id: null, value: body.value, effective_from: start, direction: "loosen", path: "step_up_delayed",
        requires: { reason: true, step_up: true, second_person: false, worker_consent: plan.worker_consent ?? false }, ends: plan.ends ?? [], earliest_effective_from: TOMORROW,
        in_force: { value: 30, version: "code_default", scope_entity_id: null }, reaches: { scope_entity_id: null, keeps_own_value: [] } } });
    }
    sent.changes.push(body);
    sent.keys.push(route.request().headers()["idempotency-key"]!);
    if (plan.lost) return route.abort();
    if (plan.late) return route.fulfill({ status: 409, json: { error: { code: "setting_loosening_too_soon", message: "", details: { earliest_effective_from: LATER } } } });
    return route.fulfill({ status: 201, json: { id: "id", key: "k", value: body.value, effective_from: start, direction: "loosen" } });
  });
  await page.goto(`${h.url}${query}`);
  const sheet = page.getByRole("dialog");
  await expect(sheet).toBeVisible({ timeout: 15_000 });
  return { sheet, sent };
}

test("a loosening goes with the whole signature and without a date the server has to accept", async () => {
  const { sheet, sent } = await serve();
  await sheet.getByRole("spinbutton", { name: t("settingsHub.policy.valueLabel") }).fill("60");
  await sheet.getByText(t("reason.settings_change.POLICY_REVIEW"), { exact: true }).click();
  await sheet.getByRole("button", { name: t("settingsHub.policy.dryRun") }).click();
  await expect(sheet.getByText(t("settingsHub.policy.startsAt", { date: fmtDateTime(TOMORROW) }))).toBeVisible();
  await sheet.locator('button[type="submit"]').click();
  await expect.poll(() => sent.changes.length).toBe(1);
  expect(sent.bindings).toHaveLength(1);
  expect(sent.changes[0]).toMatchObject({
    value: 60,
    step_up: { binding: sent.bindings[0], assertion: { ceremony_id: "ceremony", credential: { id: "signed-by-this-key" } } },
  });
  expect(sent.changes[0]).not.toHaveProperty("effective_from");
}, 30_000);

test("a day too early is answered with the earliest moment, and that moment's day is taken", async () => {
  const { sheet, sent } = await serve();
  await sheet.getByRole("spinbutton", { name: t("settingsHub.policy.valueLabel") }).fill("60");
  await sheet.getByText(t("reason.settings_change.POLICY_REVIEW"), { exact: true }).click();
  const day = sheet.getByRole("textbox", { name: t("settingsHub.policy.effectiveFrom") });
  await day.fill("2026-12-28");
  await day.blur();
  await sheet.locator('button[type="submit"]').click();
  await expect(sheet.getByText(t("settingsHub.error.setting_loosening_too_soon", { earliest: fmtDateTime(TOMORROW) }))).toBeVisible();
  expect(sent.changes).toEqual([]);

  await day.fill("2026-12-29");
  await day.blur();
  await sheet.locator('button[type="submit"]').click();
  await expect.poll(() => sent.changes.length).toBe(1);
  expect(sent.changes[0]).toHaveProperty("effective_from", "2026-12-29T00:00:00+09:00");
  expect(sent.plans, "one question to the server a press").toHaveLength(2);
}, 30_000);

test("a colleague's planned change that ends is named before anything is saved", async () => {
  const ends = [{ id: "planned", value: 60, effective_from: "2026-12-29T03:00:00Z" }];
  const { sheet, sent } = await serve("?planned", { ends });
  // The value in force may be entered again: it takes the planned one back.
  await sheet.getByRole("spinbutton", { name: t("settingsHub.policy.valueLabel") }).fill("30");
  await sheet.getByText(t("reason.settings_change.POLICY_REVIEW"), { exact: true }).click();
  const save = sheet.locator('button[type="submit"]');
  await save.click();
  const told = sheet.getByText(t("settingsHub.policy.endsPlanned", { value: t("settingsHub.unit.minutes", { value: 60 }) }));
  await expect(told).toBeVisible();
  expect(sent.changes).toEqual([]);
  await save.click();
  await expect.poll(() => sent.changes.length).toBe(1);
  expect(sent.changes[0]).not.toHaveProperty("worker_consent");
}, 30_000);

test("a change to the workers' disadvantage is saved only with their consent confirmed", async () => {
  const { sheet, sent } = await serve("", { worker_consent: true });
  await sheet.getByRole("spinbutton", { name: t("settingsHub.policy.valueLabel") }).fill("60");
  await sheet.getByText(t("reason.settings_change.POLICY_REVIEW"), { exact: true }).click();
  await sheet.locator('button[type="submit"]').click();
  const consent = sheet.getByRole("checkbox", { name: t("settingsHub.policy.workerConsentRequired") });
  await expect(consent).toBeVisible();
  expect(sent.bindings, "no passkey is asked for a change that cannot be saved yet").toEqual([]);
  await sheet.getByText(t("settingsHub.policy.workerConsentRequired"), { exact: true }).click();
  await expect(consent).toBeChecked();
  await sheet.locator('button[type="submit"]').click();
  await expect.poll(() => sent.changes.length).toBe(1);
  expect(sent.changes[0]).toMatchObject({ value: 60, worker_consent: true });
}, 30_000);

test("a value that a planned one takes over from says so before it is saved", async () => {
  const { sheet, sent } = await serve("?later");
  await sheet.getByRole("spinbutton", { name: t("settingsHub.policy.valueLabel") }).fill("45");
  await sheet.getByText(t("reason.settings_change.POLICY_REVIEW"), { exact: true }).click();
  const save = sheet.locator('button[type="submit"]');
  await save.click();
  await expect(sheet.getByText(t("settingsHub.policy.overtaken", { date: fmtDateTime(LATER), value: t("settingsHub.unit.minutes", { value: 60 }) }))).toBeVisible();
  expect(sent.changes).toEqual([]);
  await save.click();
  await expect.poll(() => sent.changes.length).toBe(1);
}, 30_000);

test("holding overtime is not promised for a day before the work rules are confirmed", async () => {
  const { sheet, sent } = await serve("?overtime");
  await sheet.getByText(t("settingsHub.code.approval"), { exact: true }).click();
  await sheet.getByRole("button", { name: t("settingsHub.policy.dryRun") }).click();
  await expect(sheet.getByText(t("settingsHub.policy.heldAfterConfirmation"))).toBeVisible();
  await expect(sheet.getByText(t("settingsHub.policy.countsFromDay", { date: fmtDate("2026-12-30") }))).toHaveCount(0);
  expect(sent.plans).toHaveLength(1);
}, 30_000);

test("after a lost answer the saved change is found by its request, not saved a second time", async () => {
  const { sheet, sent } = await serve("", { lost: "APPLIED" });
  await sheet.getByRole("spinbutton", { name: t("settingsHub.policy.valueLabel") }).fill("60");
  await sheet.getByText(t("reason.settings_change.POLICY_REVIEW"), { exact: true }).click();
  await sheet.locator('button[type="submit"]').click();
  await sheet.getByRole("button", { name: t("requestOutcome.check") }).click();
  await expect(sheet.getByRole("button", { name: t("requestOutcome.check") })).toHaveCount(0);
  await expect.poll(() => h.page.evaluate(() => document.title)).toBe("closed id");
  expect(sent.changes).toHaveLength(1);
  expect(sent.bindings, "the passkey is asked once").toHaveLength(1);
}, 30_000);

test("after a lost answer to a change that was refused the form opens again", async () => {
  const { sheet, sent } = await serve("", { lost: "REFUSED" });
  const value = sheet.getByRole("spinbutton", { name: t("settingsHub.policy.valueLabel") });
  await value.fill("60");
  await sheet.getByText(t("reason.settings_change.POLICY_REVIEW"), { exact: true }).click();
  await sheet.locator('button[type="submit"]').click();
  await sheet.getByRole("button", { name: t("requestOutcome.check") }).click();
  await expect(sheet).toContainText(t("requestOutcome.code.command_settled"));
  await value.fill("45");
  await expect(sheet.locator('button[type="submit"]')).toBeEnabled();
  expect(sent.changes).toHaveLength(1);
}, 30_000);

test("a day that has become too early since the effect was shown is refused where it is entered", async () => {
  const { sheet, sent } = await serve("", { late: true });
  await sheet.getByRole("spinbutton", { name: t("settingsHub.policy.valueLabel") }).fill("60");
  await sheet.getByText(t("reason.settings_change.POLICY_REVIEW"), { exact: true }).click();
  const day = sheet.getByRole("textbox", { name: t("settingsHub.policy.effectiveFrom") });
  await day.fill("2026-12-29");
  await sheet.getByRole("button", { name: t("settingsHub.policy.dryRun") }).click();
  await expect(sheet.getByText(t("settingsHub.policy.startsAt", { date: fmtDateTime(TOMORROW) }))).toBeVisible();
  await sheet.locator('button[type="submit"]').click();
  const tooSoon = sheet.getByText(t("settingsHub.error.setting_loosening_too_soon", { earliest: fmtDateTime(LATER) }));
  await expect(tooSoon).toBeVisible();
  await day.fill("2026-12-30");
  await day.blur();
  await expect(tooSoon, "the corrected day is not refused").toHaveCount(0);
  expect(sent.changes).toHaveLength(1);
}, 30_000);

test("an hour of the day is picked as a time, not typed as a number of hours", async () => {
  const { sheet } = await serve("?hour");
  const hour = selectTrigger(h.page, t("settingsHub.policy.valueLabel"));
  await expect(hour).toContainText("20:00");
  await hour.click();
  await expect(h.page.getByRole("option")).toHaveCount(24);
  await h.page.getByRole("option", { name: "22:00", exact: true }).click();
  await expect(hour).toContainText("22:00");
  await expect(sheet).not.toContainText(t("settingsHub.unit.hours", { value: 20 }));
}, 30_000);
