// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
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
      import { buildConsoleStatusSegments } from '/apps/web/src/features/people/ui/roster-console-data.tsx';
      await loadCatalog('ko');
      document.documentElement.dataset.experience = 'console';
      // The roster's status range as pages land: one, ten and a hundred pages of a 3,002-person list.
      const range = end => buildConsoleStatusSegments({ status: 'ACTIVE', rangeTotal: 3002, displayedCount: end, rangeStart: 1, rangeEnd: end,
        sel: { kind: 'ids', ids: new Set() }, openPerson: undefined, sort: 'name' }).find(s => s.id === 'range').content;
      createRoot(document.getElementById('root')).render(h('main', { 'data-ready': '' },
        [100, 1000, 3002].map(end => h('p', { key: end, 'data-end': end }, h('span', { 'data-range': '' }, range(end)), h('b', null, 'next')))));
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
  const widths = await page.locator("[data-range]").evaluateAll(els => els.map(el => el.getBoundingClientRect().width));
  expect(new Set(widths).size).toBe(1);
  expect(await page.locator("b").evaluateAll(els => new Set(els.map(el => el.getBoundingClientRect().x)).size)).toBe(1);
  expect(await page.getByText(t("people.status.barRange", { start: 1, end: 100 }), { exact: true }).count()).toBe(1);
  expect(await page.locator("[data-end='100']").textContent()).not.toMatch(/3,002/);
});
