// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

let mounted: MountedGallery;

beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "roster-index-range-test",
    readySelector: "[data-ready]",
    viewport: { width: 1280, height: 720 },
    moduleCode: `
      import '/apps/web/src/app.css';
      import { createElement as h, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { loadCatalog, t } from '@console/i18n';
      import { IndexBar } from '/apps/web/src/ui/index-bar/index-bar.tsx';
      import { RosterIndexRange } from '/apps/web/src/features/people/ui/roster-index-range.tsx';
      import { CHOSUNG } from '/apps/web/src/features/people/ui/roster-console-data.tsx';
      await loadCatalog('ko');
      document.documentElement.dataset.experience = 'console';
      const setters = new Set();
      window.setPage = page => setters.forEach(set => set(page));
      // The roster's bar as it draws it: before the list's first page there is no row and no total.
      function Bar() {
        const [page, setPage] = useState({ end: 0, total: 0 });
        setters.add(setPage);
        return h(IndexBar, { label: t('people.index.label'), items: CHOSUNG.map(ch => ({ id: ch, label: ch })), onSelect: () => {},
          range: h(RosterIndexRange, { start: page.end > 0 ? 1 : 0, end: page.end, total: page.total, shown: page.end > 0 }),
          prev: { label: t('people.index.prev'), onPress: () => {} }, next: { label: t('people.index.next'), onPress: () => {} } });
      }
      // The list column beside the filter rail at 1280 px, with the record pane open at 1440 px, and with it open at 1280 px.
      createRoot(document.getElementById('root')).render(h('main', { 'data-ready': '' },
        [1072, 792, 620].map(width => h('div', { key: width, 'data-width': width, style: { width } }, h(Bar)))));
    `,
  });
}, 60_000);
afterAll(async () => {
  await mounted?.close();
});

type Page = { end: number; total: number };
const setPage = (page: Page) => mounted.page.evaluate(p => (window as unknown as { setPage: (p: Page) => void }).setPage(p), page);
// Each bar's height, and where its end group and pager buttons sit.
const boxes = () => mounted.page.locator("[data-width] [role=region]").evaluateAll(bars => bars.map(bar => {
  const end = bar.lastElementChild!;
  return [bar, end, ...end.querySelectorAll("button")].map(el => { const r = el.getBoundingClientRect(); return el === bar ? Math.round(r.height) : `${Math.round(r.x)},${Math.round(r.y)}`; });
}));
// The readout's text sits flush to the end of its held place, against the pager, as the people board draws it.
const shown = async ({ end, total }: Page) => {
  const text = mounted.page.getByText(t("people.index.range", { start: 1, end, total }), { exact: true });
  await expect.poll(() => text.count()).toBe(3);
  const gaps = await text.evaluateAll(els => els.map(el => Math.round(el.parentElement!.getBoundingClientRect().right - el.getBoundingClientRect().right) || 0));
  expect(gaps, `1–${end} of ${total} flush`).toEqual([0, 0, 0]);
};

// The readout used to arrive with the list's first page. Where the column had no room for it beside the letters, the
// end group wrapped onto a second line as it arrived: the pager dropped 28 px under the pointer and the list below it.
test("the bar keeps its lines and its pager where they were drawn when the list's first page arrives", async () => {
  const { page } = mounted;
  await page.evaluate(() => document.fonts.ready.then(() => undefined));
  const before = await boxes();
  for (const total of [429, 3002]) {
    for (const end of [100, Math.min(1000, total), total]) {
      await setPage({ end, total });
      await shown({ end, total });
      expect(await boxes(), `1–${end} of ${total}`).toEqual(before);
    }
    // A filter that matches no one empties the readout; the bar stays as it is.
    await setPage({ end: 0, total: 0 });
    await expect.poll(() => page.locator("[data-width] [role=region] > :last-child").first().innerText()).toBe("");
    expect(await boxes(), `none after ${total}`).toEqual(before);
  }
});

test("at phone width the pager keeps its place when the list's first page arrives", async () => {
  const { page } = mounted;
  await page.setViewportSize({ width: 390, height: 844 });
  await page.locator("[data-width]").evaluateAll(bars => bars.forEach(bar => ((bar as HTMLElement).style.width = "390px")));
  await setPage({ end: 0, total: 0 });
  const before = await boxes();
  await setPage({ end: 100, total: 3002 });
  await shown({ end: 100, total: 3002 });
  expect(await boxes()).toEqual(before);
});
