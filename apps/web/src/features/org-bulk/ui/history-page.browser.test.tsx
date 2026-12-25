// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

let mounted: MountedGallery;

// The history as the org page embeds it in Console's fixed-height desktop frame, its reads already answered.
beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "org-history-frame-test",
    readySelector: "[data-pane-grid] table",
    viewport: { width: 1040, height: 720 },
    moduleCode: `
      import React from 'react';
      import { createRoot } from 'react-dom/client';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { loadCatalog } from '@console/i18n';
      import { PageHeadingLevel, PageScope } from '/apps/web/src/ui/page/page-scope.ts';
      import { HistoryPage } from '/apps/web/src/features/org-bulk/ui/history-page.tsx';
      import '/apps/web/src/app.css';
      await loadCatalog('ko');
      document.documentElement.dataset.experience = 'console';
      document.documentElement.dataset.theme = 'light';
      const client = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity, retry: false } } });
      const at = new Date(Date.now() - 3600_000).toISOString();
      const reads = {
        '/api/v1/org-structure/batches': { items: [{ id: 'b1', kind: 'APPLY', undoes: null, undone_by: null, undoable: true,
          actor_id: 'a1', actor_name: 'Admin', actions: ['org_unit.setup_create'], unit_names: ['Quality', 'Safety', 'Tools'], created_at: at,
          units: ['u1', 'u2', 'u3'].map((org_unit_id, op_index) => ({ org_unit_id, version: 1, op_index })) }] },
        '/api/v1/entity-setup/batches': { items: [] },
        '/api/v1/org-changes': { items: [] },
        '/api/v1/org-structure': { phase: 'SETUP', entities: [['Alpha', ['u1', 'Quality'], ['u2', 'Safety']], ['Beta', ['u3', 'Tools']]].map(([name, ...units]) => ({ id: name, kind: 'LEGAL_ENTITY', name,
          children: [{ id: name + '-hq', kind: 'WORKPLACE', name: name + ' HQ', children: units.map(([id, unit]) => ({ id, kind: 'DEPARTMENT', name: unit, children: [] })) }] })) },
      };
      window.undone = [];
      const network = window.fetch;
      window.fetch = (input, init) => {
        const { method, url } = new Request(input, init);
        const path = new URL(url).pathname;
        if (path === '/api/v1/org-structure/batches/b1/undo') {
          if (method === 'GET') return Promise.resolve(Response.json({ people: 2 }));
          window.undone.push(path);
          if (window.refuse) {
            reads['/api/v1/org-structure/batches'].items[0] = { ...reads['/api/v1/org-structure/batches'].items[0], undo_blocked_by: 'LATER_CHANGE' };
            return Promise.resolve(Response.json({ error: { code: 'undo_conflict', message: 'undo_conflict' } }, { status: 409 }));
          }
          reads['/api/v1/org-structure/batches'].items[0] = { ...reads['/api/v1/org-structure/batches'].items[0], undoable: false, undone_by: 'b2' };
          return Promise.resolve(Response.json({ batch_id: 'b2' }));
        }
        return path in reads ? Promise.resolve(Response.json(reads[path])) : network(input, init);
      };
      createRoot(document.getElementById('root')).render(
        React.createElement(QueryClientProvider, { client },
          React.createElement(PageScope.Provider, { value: { landmark: true, embedded: true } },
            React.createElement(PageHeadingLevel.Provider, { value: 2 }, React.createElement(HistoryPage)))));
    `,
  });
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

const grid = () => mounted.page.locator("[data-pane-grid]").evaluate(el => {
  const { top, height } = el.getBoundingClientRect();
  return { top, height };
});

// The recorded dates open from one control in the filter row; Escape closes it and gives the control its focus back.
const pickDates = async (dates: Partial<Record<"from" | "to", string>>) => {
  const { page } = mounted;
  await page.getByRole("button", { name: new RegExp(`^${t("orgHistory.filter.recorded")} `) }).first().click();
  for (const [end, date] of Object.entries(dates) as ["from" | "to", string][]) {
    const field = page.getByLabel(t(`orgHistory.filter.${end}`), { exact: true });
    await field.fill(date);
    await field.press("Tab");
  }
};

test("the row's undo opens what goes and where, and only the pane's button undoes it", async () => {
  const { page } = mounted;
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.reload();
  const made = t("orgHistory.batch.org", { count: 3, actions: t("enum.orgHistoryAction.org_unit.setup_create") });
  const undo = t("orgHistory.undoLabel", { target: made });
  const list = page.locator("[data-pane-grid] table");
  const top = () => list.evaluate(el => el.getBoundingClientRect().top);
  await element(list).toBeVisible();
  const before = await top();
  await list.getByRole("button", { name: undo, exact: true }).click();
  const pane = page.getByRole("complementary", { name: made, exact: true });
  await element(pane).toContainText("Alpha");
  await element(pane).toContainText(t("orgHistory.pane.companyUnits", { count: 2, names: "Quality, Safety" }));
  await element(pane).toContainText(t("orgHistory.pane.effect.created", { what: t("orgHistory.target.departments", { count: 3 }) }));
  expect(await top(), "opening a batch does not move the list").toBe(before);
  expect((await pane.innerText()).match(/\d{2}:\d{2}/g), "the pane tells its time once").toHaveLength(1);
  expect(await page.evaluate(() => (window as unknown as { undone: string[] }).undone)).toEqual([]);
  const commit = pane.getByRole("button", { name: undo, exact: true });
  await element(commit).toBeFocused();
  await page.keyboard.press("Enter");
  await element(commit).toHaveCount(0);
  await element(pane).toContainText(t("orgHistory.block.undone"));
  expect(await page.evaluate(() => (window as unknown as { undone: string[] }).undone)).toHaveLength(1);
  await element(page.locator("#history-batch")).toBeFocused();
});

const opened = async () => {
  const { page } = mounted;
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.reload();
  const made = t("orgHistory.batch.org", { count: 3, actions: t("enum.orgHistoryAction.org_unit.setup_create") });
  const undo = t("orgHistory.undoLabel", { target: made });
  return { page, row: page.locator("[data-pane-grid] table").getByRole("button", { name: undo, exact: true }), pane: page.getByRole("complementary", { name: made, exact: true }), undo };
};
const undone = () => mounted.page.evaluate(() => (window as unknown as { undone: string[] }).undone);

test("Enter held on the row's undo opens the batch and undoes nothing", async () => {
  const { page, row, pane, undo } = await opened();
  await row.focus();
  await page.keyboard.down("Enter");
  await element(pane.getByRole("button", { name: undo, exact: true })).toBeFocused();
  await page.keyboard.down("Enter");
  await page.keyboard.down("Enter");
  await page.keyboard.up("Enter");
  expect(await undone()).toEqual([]);
  await page.keyboard.press("Enter");
  await element.poll(undone).toHaveLength(1);
});

test("a refused undo says why after its button is gone, and the keyboard stays with the batch", async () => {
  const { page, row, pane, undo } = await opened();
  await page.evaluate(() => { (window as unknown as { refuse: boolean }).refuse = true; });
  await row.click();
  await pane.getByRole("button", { name: undo, exact: true }).press("Enter");
  await element(pane.getByRole("button", { name: undo, exact: true })).toHaveCount(0);
  await element(pane.getByRole("alert")).toContainText(t("orgHistory.refused.undo_conflict"));
  await element(pane).toContainText(t("orgHistory.block.later"));
  await element(page.locator("#history-batch")).toBeFocused();
});

test("an undone batch stays open under the filter it no longer meets", async () => {
  const { page, row, pane, undo } = await opened();
  await page.getByRole("checkbox", { name: t("orgHistory.filter.undoable") }).check();
  await row.click();
  await pane.getByRole("button", { name: undo, exact: true }).press("Enter");
  await element(page.locator("[data-pane-grid] table")).toHaveCount(0);
  await element(pane).toContainText(t("orgHistory.block.undone"));
  await element(page.locator("#history-batch")).toBeFocused();
  await pane.getByRole("button", { name: t("common.closePanel") }).click();
  await element(page.getByRole("status").filter({ hasText: t("orgHistory.filter.undoable") })).toBeFocused();
});

const closeDates = async () => {
  await mounted.page.keyboard.press("Escape");
  await element(mounted.page.getByRole("button", { name: new RegExp(`^${t("orgHistory.filter.recorded")} `) }).first()).toBeFocused();
};

// The filter row is nearly full on desktop: a reset that mounted with the first filter wrapped it, and the fixed frame
// gave the list a line less, moving it down under the pointer. It wraps at 1040 px here and at 1280 px on Linux fonts.
for (const width of [1040, 1280]) {
  test(`committing a date filter at ${width} px leaves the list where it stood`, async () => {
    const { page } = mounted;
    await page.setViewportSize({ width, height: 720 });
    await page.reload();
    await element(page.locator("[data-pane-grid] table")).toBeVisible();
    await page.evaluate(() => document.fonts.ready);
    const reset = page.getByRole("button", { name: t("orgHistory.filter.reset"), exact: true });
    const actor = page.getByLabel(t("orgHistory.filter.actor"), { exact: true });

    // Unfiltered, the reset's room is held, but nothing there is announced or reached by Tab.
    await element(reset).toHaveCount(0);
    await actor.focus();
    await page.keyboard.press("Tab");
    expect(await page.evaluate(() => document.activeElement?.textContent)).not.toBe(t("orgHistory.filter.reset"));
    const before = await grid();

    await pickDates({ from: "2020-01-01" });
    await closeDates();
    await element(reset).toBeVisible();
    expect(await grid()).toEqual(before);
    await actor.focus();
    await page.keyboard.press("Tab");
    await element(reset).toBeFocused();
  });
}

test("resetting the filters clears both dates, so the list comes back", async () => {
  const { page } = mounted;
  await page.reload();
  await element(page.locator("[data-pane-grid] table")).toBeVisible();
  await pickDates({ from: "2020-01-01", to: "2020-01-02" });
  await closeDates();
  await element(page.locator("[data-pane-grid] table")).toHaveCount(0);
  await page.getByRole("button", { name: t("orgHistory.filter.reset"), exact: true }).click();
  await element(page.locator("[data-pane-grid] table")).toBeVisible();
  await element(page.getByRole("button", { name: `${t("orgHistory.filter.recorded")} ${t("common.dateRange.all")}`, exact: true })).toBeVisible();
});

test("an end date refused for coming before the start is gone when the dates are opened again", async () => {
  const { page } = mounted;
  await page.reload();
  await element(page.locator("[data-pane-grid] table")).toBeVisible();
  const to = page.getByLabel(t("orgHistory.filter.to"), { exact: true });
  await pickDates({ from: "2020-01-05", to: "2020-01-01" });
  await element(to).toHaveAttribute("aria-invalid", "true");
  await closeDates();
  await page.getByRole("button", { name: t("orgHistory.filter.reset"), exact: true }).click();
  await pickDates({});
  await element(to).toHaveValue("");
  await element(page.getByLabel(t("orgHistory.filter.from"), { exact: true })).toHaveValue("");
});
