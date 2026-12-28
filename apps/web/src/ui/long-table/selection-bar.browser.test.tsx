// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect as dom } from "@playwright/test";
import { afterAll, beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;

beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "long-table-selection-bar",
    readySelector: '[data-row-id="P3"]',
    viewport: { width: 1440, height: 700 },
    // Sixty people: in a pane that gives the list its height and scrolls it, on its own and with a line of totals under it as
    // the employee list has, and on a page that scrolls.
    moduleCode: `
      import { createElement as h, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { loadCatalog, t } from '@console/i18n';
      import { Button } from '/apps/web/src/ui/button/button.tsx';
      import { LongTable } from '/apps/web/src/ui/long-table/long-table.tsx';
      import roster from '/apps/web/src/features/people/ui/roster.module.css';
      import { ListSummaryFooter } from '/apps/web/src/ui/patterns/list-record-parts.tsx';
      import frame from '/apps/web/src/ui/patterns/list-record.module.css';
      import { StatusDock } from '/apps/web/src/ui/status-dock/status-dock.tsx';
      import '/apps/web/src/app.css';
      await loadCatalog('ko');
      document.documentElement.dataset.experience = 'console';
      const rows = Array.from({ length: 60 }, (_, i) => ({ id: 'P' + (i + 1) }));
      const columns = [{ id: 'name', header: 'Name', rowHeader: true, cell: r => r.id, width: 200 }, { id: 'unit', header: 'Unit', cell: () => 'Assembly', width: 200 }];
      function Harness() {
        const [selection, setSelection] = useState({ kind: 'ids', ids: new Set() });
        window.picked = [...selection.ids];
        window.release = () => setSelection({ kind: 'ids', ids: new Set() });
        const table = h(LongTable, { label: 'Rows', rows, columns, rowId: r => r.id, hasMore: false, onLoadMore: () => {}, empty: 'None', density: 'compact', mobileLayout: 'compact',
          selection, onSelectionChange: setSelection, countUnit: 'person', selectionActions: h(Button, null, 'Appoint') });
        const [receipt, setReceipt] = useState(false);
        window.receive = () => setReceipt(true);
        const pane = height => h('main', { className: roster.tableWrap, style: { height } }, table);
        if (location.hash === '#foot') return h('div', { 'data-pattern': 'list-record', style: { height: 500, display: 'flex', flexDirection: 'column' } }, pane('auto'), h(ListSummaryFooter, { start: 'Regular 60' }));
        // The desktop's list frame between the shell's bars, which makes room for the dock under its rows.
        if (location.hash === '#frame') return h('main', { id: 'main', ref: () => { for (const [side, size] of [['top', 40], ['bottom', 24], ['start', 0]]) document.documentElement.style.setProperty('--frame-' + side, size + 'px'); } }, h('div', { className: frame.frame, 'data-pattern': 'list-record' },
          h('div', { style: { flex: '1 1 0%', minHeight: 0, overflow: 'auto' } }, table), h(ListSummaryFooter, { start: 'Regular 60' }), receipt && h(StatusDock, null, h('div', { style: { width: 360, height: 60 } }, 'Recorded'))));
        if (location.hash === '#receipt') return h('main', null, h('p', { style: { height: 400 } }, 'Above'), table, h(StatusDock, null, h('div', { style: { width: 360, height: 60 } }, 'Recorded')));
        return location.hash === '#page' ? h('main', null, h('p', { style: { height: 400 } }, 'Above'), table) : pane(500);
      }
      createRoot(document.getElementById('root')).render(h(Harness));
    `,
  });
}, 60_000);

afterAll(async () => { await mounted?.close(); });

const box = (id: string) => mounted.page.locator(`[data-row-id="${id}"]`).getByRole("checkbox").locator("xpath=ancestor::label[1]");
/** Where every drawn row stands on the screen. */
const places = () => mounted.page.locator("[data-row-id]").evaluateAll((rows) => Object.fromEntries(rows.map((r) => [(r as HTMLElement).dataset.rowId, Math.round(r.getBoundingClientRect().top)])));
const said = (count: number) => mounted.page.getByRole("status").filter({ hasText: t("uiLongTable.selection.ids", { count, unit: "person" }) });
const open = async (width: number, height: number, hash = "") => {
  await mounted.page.setViewportSize({ width, height });
  await mounted.page.evaluate((to) => { location.hash = to; }, hash);
  await mounted.page.reload();
  await dom(box("P3")).toBeVisible();
};
/** The rows drawn both times stand where they stood. */
const still = async (before: Record<string, number>) => {
  const now = await places(), both = Object.keys(before).filter((id) => id in now);
  expect(both.length).toBeGreaterThan(5);
  expect(both.map((id) => [id, now[id]])).toEqual(both.map((id) => [id, before[id]]));
};

test.each([1440, 390])("at %i px no row moves as the first person is ticked, so the second press takes the next one", async (width) => {
  await open(width, 700);
  const before = await places();
  const third = (await box("P3").boundingBox())!, fourth = (await box("P4").boundingBox())!;
  // Two presses aimed before the first: nothing is looked at in between.
  await mounted.page.mouse.click(third.x + third.width / 2, third.y + third.height / 2);
  await dom(said(1)).toBeVisible();
  await still(before);
  await mounted.page.mouse.click(fourth.x + fourth.width / 2, fourth.y + fourth.height / 2);
  await dom(said(2)).toBeVisible();
  expect(await mounted.page.evaluate(() => (window as unknown as { picked: string[] }).picked)).toEqual(["P3", "P4"]);
});

test.each([1440, 768, 390])("at %i px a receipt still on the screen lies above the bar, and the act takes the press", async (width) => {
  await open(width, 700, "receipt");
  await box("P3").click();
  const act = mounted.page.getByRole("button", { name: "Appoint", exact: true });
  await act.click();
  const at = await mounted.page.evaluate(() => ({ receipt: document.querySelector("[data-status-dock]")!.getBoundingClientRect().bottom, bar: document.querySelector("[data-selection-bar]")!.getBoundingClientRect().top }));
  expect(at.receipt).toBeLessThanOrEqual(at.bar);
  // Not far above it either: what lies between are the people being chosen.
  expect(at.bar - at.receipt).toBeLessThanOrEqual(40);
});

test("on a desktop a receipt that comes while people are ticked stands where it stays", async () => {
  await open(1440, 700, "frame");
  await box("P3").click();
  await dom(said(1)).toBeVisible();
  const at = (selector: string) => mounted.page.locator(selector).evaluate((el) => Math.round(el.getBoundingClientRect().top));
  await mounted.page.evaluate(() => { (window as unknown as { receive: () => void }).receive(); });
  await dom(mounted.page.locator("[data-status-dock]")).toBeVisible();
  const came = [await at("[data-status-dock]"), await at("[data-selection-bar]")];
  await mounted.page.evaluate(() => new Promise<void>((done) => { document.dispatchEvent(new Event("scroll")); requestAnimationFrame(() => requestAnimationFrame(() => done())); }));
  expect([await at("[data-status-dock]"), await at("[data-selection-bar]")]).toEqual(came);
  expect(came[1]! + 20).toBeLessThan(700);
});

test("at the end of the list a tick taken off again moves nobody either", async () => {
  await open(1440, 700);
  await mounted.page.getByRole("grid", { name: "Rows" }).evaluate((list) => { list.scrollTop = list.scrollHeight; });
  await box("P58").click();
  // With the bar there, the list has a little further to go.
  await mounted.page.getByRole("grid", { name: "Rows" }).evaluate((list) => { list.scrollTop = list.scrollHeight; });
  await dom(box("P60")).toBeVisible();
  const before = await places();
  await box("P58").click();
  await dom(said(0)).toBeVisible();
  await still(before);
  // Given up with its own button, or by the page once the work is done, it goes.
  await box("P59").click();
  await mounted.page.getByRole("button", { name: t("uiLongTable.selection.clear"), exact: true }).click();
  await dom(said(0)).toHaveCount(0);
  await box("P59").click();
  await mounted.page.evaluate(() => (window as unknown as { release: () => void }).release());
  await dom(said(0)).toHaveCount(0);
});

test.each([1440, 390])("on a page that ends below the screen the bar is in view with the first tick at %i px", async (width) => {
  await open(width, 600, "page");
  await box("P3").click();
  await dom(said(1)).toBeInViewport({ ratio: 1 });
});

test.each([["foot", 1440], ["", 1440], ["page", 1440], ["page", 390]] as const)("the lowest row in view keeps its tick and its focus in view as it is ticked (%s, %i px)", async (hash, width) => {
  await open(width, 700, hash);
  const edge = "Math.min(innerHeight, document.querySelector('[role=grid]').getBoundingClientRect().bottom)";
  const lowest = await mounted.page.evaluate<string>(`[...document.querySelectorAll('[data-row-id]')].filter(r => r.getBoundingClientRect().bottom <= ${edge}).at(-1).dataset.rowId`);
  const before = await places();
  await box(lowest).click();
  await dom(said(1)).toBeInViewport({ ratio: 1 });
  const row = await mounted.page.locator(`[data-row-id="${lowest}"]`).evaluate((r) => {
    const { bottom } = r.getBoundingClientRect(), bar = document.querySelector("[data-selection-bar]")!.getBoundingClientRect();
    return { covered: Math.max(0, Math.round(bottom - bar.top)), focused: r.contains(document.activeElement) };
  });
  expect(row).toEqual({ covered: 0, focused: true });
  // Over a line of totals the bar needs no room of the rows.
  if (hash === "foot") await still(before);
});
