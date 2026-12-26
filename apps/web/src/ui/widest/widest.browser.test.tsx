// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { loadCatalog } from "@console/i18n";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;

beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "widest-test",
    readySelector: "[data-ready]",
    viewport: { width: 1280, height: 720 },
    moduleCode: `
      import '/apps/web/src/app.css';
      import { createElement as h } from 'react';
      import { createRoot } from 'react-dom/client';
      import { loadCatalog, t } from '@console/i18n';
      import { HeldCount, Widest } from '/apps/web/src/ui/widest/widest.tsx';
      await loadCatalog('ko');
      document.documentElement.dataset.experience = 'console';
      // A range readout as pages land (one and ten pages of a 3,002-row list) and at its last rows, held at its widest.
      const text = (start, end) => [start, end].map(n => n.toLocaleString('en')).join('–') + ' of 3,002';
      const range = ([start, end]) => h(Widest, { widest: text(3002, 3002) }, text(start, end));
      // Drawn in the boot face, and in the full face a document falls back to when the boot face misses its window.
      // A total at the end of its place, in a face whose digits differ in width: a one is narrower than a zero.
      const total = h('p', { 'data-total': '', style: { fontFamily: '"Pretendard Variable"', fontVariantNumeric: 'proportional-nums' } },
        h(Widest, { align: 'end', widest: '99,999 people' }, h(HeldCount, { n: 1111, text: '1,111 people' })));
      createRoot(document.getElementById('root')).render(h('main', { 'data-ready': '' }, total, ['boot', 'full'].map(face =>
        h('div', { key: face, 'data-face': face, style: face === 'full' ? { fontFamily: '"Pretendard Variable"' } : undefined },
          [[1, 100], [1, 1000], [2903, 3002]].map(([start, end]) => h('p', { key: end, 'data-end': end }, h('span', { 'data-range': '' }, range([start, end])), h('b', null, 'next')))))));
    `,
  });
}, 60_000);
afterAll(async () => {
  await mounted?.close();
});

// The count grew a digit and a comma as pages landed, and moved the segments after it.
test("a growing count keeps its width, and the width it holds never reads as a value", async () => {
  const { page } = mounted;
  await page.evaluate(() => document.fonts.ready.then(() => undefined));
  for (const face of ["boot", "full"]) {
    const drawn = page.locator(`[data-face=${face}]`);
    const widths = await drawn.locator("[data-range]").evaluateAll(els => els.map(el => el.getBoundingClientRect().width));
    expect(new Set(widths).size, face).toBe(1);
    expect(await drawn.locator("b").evaluateAll(els => new Set(els.map(el => el.getBoundingClientRect().x)).size), face).toBe(1);
    expect(await drawn.getByText("1–100 of 3,002", { exact: true }).count()).toBe(1);
    expect(await drawn.locator("[data-end='100']").textContent()).not.toMatch(/3,002–/);
  }
});

// The room was drawn as zeros, a digit at a time: wider than the count in a face without tabular digits, it held the
// count off the edge its place is aligned to.
test("a count that is the largest it has had fills its room in any face", async () => {
  const { page } = mounted;
  await page.evaluate(() => document.fonts.load('1em "Pretendard Variable"', "1").then(() => undefined));
  const [place, count] = await page.locator("[data-total]").evaluate(el => {
    const end = (node: Element) => node.getBoundingClientRect().right;
    return [end(el.querySelector("[data-align=end]")!), end(el.querySelector("[data-align=start]")!.firstElementChild!)];
  });
  expect(Math.abs(place! - count!)).toBeLessThan(0.02);
});
