// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;

beforeAll(async () => {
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
      const letters = ['ㄱ', 'ㄴ', 'ㄷ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅅ', 'ㅇ', 'ㅈ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ'].map(ch => ({ id: ch, label: ch }));
      // The roster's bar: the range readout arrives with the list's first page, then its total.
      const range = total => total === undefined ? undefined
        : h(Widest, { align: 'end', widest: t('people.index.range', { start: total, end: total, total }) }, t('people.index.range', { start: 1, end: 100, total }));
      const setters = new Set();
      window.setTotal = total => setters.forEach(set => set(total));
      function Bar() {
        const [total, setTotal] = useState(undefined);
        setters.add(setTotal);
        return h(IndexBar, { label: t('people.index.label'), items: letters, onSelect: () => {}, range: range(total),
          prev: { label: t('people.index.prev'), onPress: () => {} }, next: { label: t('people.index.next'), onPress: () => {} } });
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

// The readout arrived after the bar was drawn and pushed the end group's edge 128 px left (a layout shift on /people).
test("the range readout arrives and widens without moving the bar's end group or its pager", async () => {
  const { page } = mounted;
  await page.evaluate(() => document.fonts.ready.then(() => undefined));
  const boxes = () => page.locator("[data-width]").evaluateAll(bars => bars.map(bar => {
    const end = bar.querySelector("[role=region]")!.lastElementChild!;
    return [end, ...end.querySelectorAll("button")].map(el => Math.round(el.getBoundingClientRect().x));
  }));
  const set = (total?: number) => page.evaluate(n => (window as unknown as { setTotal: (n?: number) => void }).setTotal(n), total);
  const before = await boxes();
  for (const total of [429, 3002]) {
    await set(total);
    await expect.poll(() => page.getByText(`1–100번째 / ${total.toLocaleString("ko-KR")}명`, { exact: true }).count()).toBe(2);
    expect(await boxes(), `total ${total}`).toEqual(before);
  }
});
