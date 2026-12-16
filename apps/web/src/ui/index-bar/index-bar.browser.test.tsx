// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { loadCatalog } from "@console/i18n";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;

beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "index-bar-test",
    readySelector: "[data-ready]",
    viewport: { width: 1280, height: 720 },
    moduleCode: `
      import '/apps/web/src/app.css';
      import { createElement as h, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { loadCatalog, t } from '@console/i18n';
      import { IndexBar } from '/apps/web/src/ui/index-bar/index-bar.tsx';
      import { Widest } from '/apps/web/src/ui/widest/widest.tsx';
      await loadCatalog('ko');
      document.documentElement.dataset.experience = 'console';
      // The roster's fourteen initial consonants, by code point.
      const letters = [0x3131, 0x3134, 0x3137, 0x3139, 0x3141, 0x3142, 0x3145, 0x3147, 0x3148, 0x314a, 0x314b, 0x314c, 0x314d, 0x314e].map(c => String.fromCharCode(c)).map(ch => ({ id: ch, label: ch }));
      // A range readout beside a pager, as a list using this bar may draw it: it arrives with the list's first page, then
      // its total, and grows as pages land, kept to the end of its held width against the pager. (The people list itself
      // shows only its total.)
      const text = (start, end, total) => [start, end].map(n => n.toLocaleString('en')).join('–') + ' of ' + total.toLocaleString('en');
      const range = ({ total, end }) => total === undefined ? undefined
        : h(Widest, { align: 'end', widest: text(total, total, total) }, h('bdi', { 'data-value': '' }, text(1, end, total)));
      const setters = new Set();
      window.setRange = range => setters.forEach(set => set(range));
      function Bar() {
        const [shown, setShown] = useState({});
        setters.add(setShown);
        return h(IndexBar, { label: t('people.index.label'), items: letters, onSelect: () => {}, range: range(shown),
          prev: { label: 'Previous range', onPress: () => {} }, next: { label: 'Next range', onPress: () => {} } });
      }
      // The list column beside the filter rail at 1280 px, and with the record pane open at 1440 px.
      createRoot(document.getElementById('root')).render(h('main', { 'data-ready': '' },
        [1072, 792].map(width => h('div', { key: width, 'data-width': width, style: { width } }, h(Bar)))));
    `,
  });
}, 60_000);
afterAll(async () => {
  await mounted?.close();
});

// The readout arrived after the bar was drawn and pushed the end group's edge 128 px left (a layout shift on /people). As
// pages land it grows inside its held width, toward its start, and its end against the pager stays where it is.
test("the range readout arrives and grows without moving the bar's end group, its pager or its own end", async () => {
  const { page } = mounted;
  await page.evaluate(() => document.fonts.ready.then(() => undefined));
  const boxes = () => page.locator("[data-width]").evaluateAll(bars => bars.map(bar => {
    const end = bar.querySelector("[role=region]")!.lastElementChild!;
    return [end, ...end.querySelectorAll("button")].map(el => Math.round(el.getBoundingClientRect().x));
  }));
  const set = (total: number, end: number) => page.evaluate(r => (window as unknown as { setRange: (r: object) => void }).setRange(r), { total, end });
  const shown = async (total: number, end: number) => {
    await expect.poll(() => page.getByText(`1–${end.toLocaleString("en")} of ${total.toLocaleString("en")}`, { exact: true }).count()).toBe(2);
    return page.locator("[data-value]").evaluateAll(els => els.map(el => Math.round(el.getBoundingClientRect().right)));
  };
  const before = await boxes();
  for (const total of [429, 3002]) {
    await set(total, 100);
    const edge = await shown(total, 100);
    expect(await boxes(), `total ${total}`).toEqual(before);
    for (const end of [400, Math.min(1000, total), total]) {
      await set(total, end);
      expect(await shown(total, end), `total ${total}, end ${end}`).toEqual(edge);
      expect(await boxes(), `total ${total}, end ${end}`).toEqual(before);
    }
  }
});

// At phone width the end group spans its own line with the readout at its start: a pager drawn before the readout sat at
// the line's start and jumped to its end when the readout arrived.
test("at phone width the pager keeps its place when the range readout arrives", async () => {
  const { page } = mounted;
  await page.setViewportSize({ width: 390, height: 844 });
  await page.locator("[data-width]").evaluateAll(bars => bars.forEach(bar => ((bar as HTMLElement).style.width = "390px")));
  const setRange = (r: object) => page.evaluate(r => (window as unknown as { setRange: (r: object) => void }).setRange(r), r);
  const pager = () => page.locator("[data-width] [role=region] > :last-child button").evaluateAll(els => els.map(el => Math.round(el.getBoundingClientRect().x)));
  await setRange({});
  await expect.poll(() => page.locator("[data-value]").count()).toBe(0);
  const before = await pager();
  await setRange({ total: 3002, end: 100 });
  await expect.poll(() => page.locator("[data-value]").count()).toBe(2);
  expect(await pager()).toEqual(before);
});
