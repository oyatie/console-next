// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import type { Checklist, ChecklistStep } from "@console/api/pending";
import { loadCatalog, t } from "@console/i18n";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

const step = (key: string, group: ChecklistStep["group"], state: ChecklistStep["state"], extra: Partial<ChecklistStep> = {}): ChecklistStep => ({
  key, group, state, action: "register", can_act: true, needs: key === "passkey" ? "own_account" : "org::edit", skippable: false,
  counts: { entities: 1, workplaces: 1, units: 1, people: 0, unplaced: 0, entity_unknown: 0 }, paths: ["one"], ...extra,
} as ChecklistStep);
const list = (steps: ChecklistStep[]): Checklist => ({ phase: "SETUP", go_live_at: null, done: steps.filter(s => s.state === "done").length, total: steps.length, steps,
  summary: { people: 0, placed: 0, unplaced: 0, entity_unknown: 0, progress: 0 } } as Checklist);
// A first run as the server sends it, before and after another administrator registers the legal entity and its
// workplace: the workplace and org steps wait until then, and every step's action, state and line change.
const firstRun = (companySet: boolean) => list([
  step("entity", "company", companySet ? "done" : "todo"),
  step("workplace", "company", companySet ? "done" : "blocked", companySet ? {} : { remedy: "create_legal_entity" }),
  step("org", "operations", companySet ? "todo" : "blocked", companySet ? {} : { remedy: "create_workplace" }),
  step("passkey", "operations", "todo", { count: 1 }),
  step("employees", "people", "todo", companySet ? { skippable: true } : { action: "import_roster" }),
  step("roles", "operations", "todo"), step("overtime", "operations", "todo", { action: "confirm_overtime_rule" }),
  step("golive", "people", "blocked", { remedy: "add_department", count: 2 }),
]);

let mounted: MountedGallery;
beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "setup-home-browser-test",
    viewport: { width: 1440, height: 900 },
    readySelector: 'tr[data-id="entity"]',
    moduleCode: `
      import '/apps/web/src/app.css';
      import { createElement as h } from 'react';
      import { createRoot } from 'react-dom/client';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from '@tanstack/react-router';
      import { configure } from '@console/api';
      import { loadCatalog } from '@console/i18n';
      import { SetupHome } from '/apps/web/src/features/onboarding/ui/setup-home.tsx';
      window.fetch = async () => new Response(JSON.stringify({ items: [] }), { status: 200, headers: { 'content-type': 'application/json' } });
      await loadCatalog('ko');
      configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
      const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ['/'] }) });
      const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
      const root = createRoot(document.getElementById('root'));
      const q = { isPending: false, error: null, data: {}, refetch: () => undefined };
      window.renderSetup = (c) => root.render(h(QueryClientProvider, { client }, h(RouterContextProvider, { router },
        h(SetupHome, { c, q, title: '할 일', titleId: 'home-title' }))));
      // Records a write of this tab, as a command does, so the next checklist reads as the viewer's own act.
      window.ownWrite = () => { void client.getMutationCache().build(client, { mutationFn: () => new Promise(() => {}) }).execute(undefined); };
      window.renderSetup(${JSON.stringify(firstRun(false))});
    `,
  });
}, 60_000);
afterAll(async () => { await mounted?.close(); });

/** Each step row's box and whether it is the open step, where the progress band's jumps sit, and the open pane. */
const layout = () => mounted.page.evaluate(() => ({
  rows: [...document.querySelectorAll("tr[data-step]")].map(tr => {
    const r = tr.getBoundingClientRect();
    return { id: tr.getAttribute("data-id"), top: Math.round(r.top), height: Math.round(r.height), current: tr.getAttribute("aria-current") };
  }),
  chips: [...document.querySelectorAll("button[aria-pressed]")].map(b => Math.round(b.getBoundingClientRect().left)),
  pane: document.querySelector('aside[data-pane="record"] h2')?.textContent,
}));
const render = (c: Checklist) => mounted.page.evaluate(async (next) => {
  (window as unknown as { renderSetup: (c: unknown) => void }).renderSetup(next);
  await new Promise(requestAnimationFrame);
}, c);

// The boards' desktop, the live suite's, and the narrowest desktop.
for (const width of [1440, 1280, 1024]) test(`a colleague's setup change re-draws cells in place and keeps this viewer's open step at ${width}px`, async () => {
  await mounted.page.setViewportSize({ width, height: 900 });
  await render(firstRun(false));
  const before = await layout();
  expect(before.rows.find(r => r.current)?.id).toBe("entity");
  await render(firstRun(true));
  const after = await layout();
  // Every row is one line in every state, so nothing below a changed step moves; the open step is still this viewer's.
  expect(after.rows).toEqual(before.rows);
  expect(after.chips).toEqual(before.chips);
  expect(after.pane).toBe(before.pane);
  expect(new Set(after.rows.map(r => r.height)).size).toBe(1);
}, 30_000);

test("picking a step opens its pane, the progress band jumps to any step, and J moves down the rows", async () => {
  await mounted.page.setViewportSize({ width: 1440, height: 900 });
  await render(firstRun(true));
  await mounted.page.locator('tr[data-id="employees"] td').first().click();
  await expect.poll(async () => (await layout()).pane).toBe("직원 등록");
  await mounted.page.getByRole("button", { name: /^4 다른 기기에 패스키 하나 더/ }).click();
  await expect.poll(async () => (await layout()).pane).toBe("다른 기기에 패스키 하나 더");
  await mounted.page.locator('tr[data-id="passkey"]').focus();
  await mounted.page.keyboard.press("j");
  await expect.poll(() => mounted.page.evaluate(() => document.activeElement?.getAttribute("data-id"))).toBe("employees");
}, 30_000);

test("the viewer's own write moves the open step on to the next unfinished one", async () => {
  await mounted.page.setViewportSize({ width: 1440, height: 900 });
  await render(firstRun(false));
  expect((await layout()).rows.find(r => r.current)?.id).toBe("entity");
  await mounted.page.locator('tr[data-id="entity"] td').first().click();
  await expect.poll(async () => (await layout()).pane).toBe("법인 등록");
  // A write of this tab's in flight: the checklist that lands with it is the viewer's own act.
  await mounted.page.evaluate(() => (window as unknown as { ownWrite: () => void }).ownWrite());
  await render(firstRun(true));
  await expect.poll(async () => (await layout()).rows.find(r => r.current)?.id).toBe("org");
  await expect.poll(async () => (await layout()).pane).toBe("조직 구성");
}, 30_000);

test("the viewer's own write leaves a pane they opened on another unfinished step where it is", async () => {
  await mounted.page.setViewportSize({ width: 1440, height: 900 });
  // The write of the previous test is still in flight, so each checklist below reads as the viewer's own act.
  await mounted.page.locator('tr[data-id="employees"] td').first().click();
  await expect.poll(async () => (await layout()).pane).toBe("직원 등록");
  const orgDone = firstRun(true);
  orgDone.steps = orgDone.steps.map(s => s.key === "org" ? { ...s, state: "done" as const } : s);
  await render(orgDone);
  await expect.poll(async () => (await layout()).rows.find(r => r.current)?.id).toBe("passkey");
  expect((await layout()).pane).toBe("직원 등록");
}, 30_000);


test("a step's one action is in its row beside the pane, and in the pane only where the pane stands in for the rows", async () => {
  await mounted.page.setViewportSize({ width: 1440, height: 900 });
  await render(firstRun(true));
  await mounted.page.locator('tr[data-id="overtime"] td').first().click();
  await expect.poll(async () => (await layout()).pane).toBe(t("setup.step.overtime"));
  const action = mounted.page.getByRole("link", { name: t("setup.fix.confirm_overtime_rule"), exact: true });
  const inPane = mounted.page.locator('aside[data-pane="record"]').getByRole("link", { name: t("setup.fix.confirm_overtime_rule"), exact: true });
  await expect.poll(() => action.count()).toBe(1);
  expect(await inPane.count()).toBe(0);
  // A phone shows the pane in place of the rows, so there the pane carries the action; back on the desk only the row does.
  await mounted.page.setViewportSize({ width: 390, height: 800 });
  await expect.poll(() => inPane.count()).toBe(1);
  expect(await action.count()).toBe(1);
  await mounted.page.setViewportSize({ width: 1440, height: 900 });
  await expect.poll(() => inPane.count()).toBe(0);
  expect(await action.count()).toBe(1);
  // Down to the narrowest desk (here without the shell's menu) the steps beside the open pane show the row's action whole.
  for (const width of [1024, 768]) {
    await mounted.page.setViewportSize({ width, height: 900 });
    await expect.poll(() => mounted.page.evaluate((name) => {
      const link = [...document.querySelectorAll("a")].find(a => a.textContent === name && !a.closest("aside"))!;
      const box = link.getBoundingClientRect();
      const steps = link.closest("[data-pane-grid] > *")!.getBoundingClientRect();
      const pane = document.querySelector('aside[data-pane="record"]')!.getBoundingClientRect();
      return box.width > 0 && box.left >= steps.left && box.right <= Math.min(steps.right, pane.left);
    }, t("setup.fix.confirm_overtime_rule"))).toBe(true);
  }
}, 30_000);
