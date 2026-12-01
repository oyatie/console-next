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
      // The roster's status range as pages land (one and ten pages of a 3,002-person list) and at its last rows.
      const range = ([start, end]) => buildConsoleStatusSegments({ status: 'ACTIVE', rangeTotal: 3002, displayedCount: end, rangeStart: start, rangeEnd: end,
        sel: { kind: 'ids', ids: new Set() }, openPerson: undefined, sort: 'name' }).find(s => s.id === 'range').content;
      // Drawn in the boot face, and in the full face a document falls back to when the boot face misses its window.
      createRoot(document.getElementById('root')).render(h('main', { 'data-ready': '' }, ['boot', 'full'].map(face =>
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
    expect(await drawn.getByText(t("people.status.barRange", { start: 1, end: 100 }), { exact: true }).count()).toBe(1);
    expect(await drawn.locator("[data-end='100']").textContent()).not.toMatch(/\d,\d{3}/);
  }
});
