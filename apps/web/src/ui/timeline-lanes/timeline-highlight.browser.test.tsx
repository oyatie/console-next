// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;

beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "timeline-highlight-test",
    readySelector: "[data-lanes-ready]",
    viewport: { width: 1440, height: 900 },
    moduleCode: `
      import '/apps/web/src/app.css';
      import { createElement as h } from 'react';
      import { createRoot } from 'react-dom/client';
      import { loadCatalog } from '@console/i18n';
      import { TimelineLanes } from '/apps/web/src/ui/timeline-lanes/timeline-lanes.tsx';
      await loadCatalog('ko');
      const item = (key, highlight) => ({ key, date: '2026-11-0' + key, title: 'Event ' + key, highlight });
      createRoot(document.getElementById('root')).render(h('main', { 'data-lanes-ready': '' },
        h('section', { className: 'card' }, h(TimelineLanes, { items: [item('1', true), item('2', false)] }))));
    `,
  });
}, 60_000);
afterAll(async () => {
  await mounted?.close();
});

const fills = (theme: "light" | "dark") => mounted.page.evaluate(mode => {
  document.documentElement.dataset.theme = mode;
  return {
    card: getComputedStyle(document.querySelector(".card")!).backgroundColor,
    highlighted: getComputedStyle(document.querySelector("li[data-highlight]")!).backgroundColor,
  };
}, theme);

test("the record just recorded stands apart from its card in the selected fill, light and dark", async () => {
  expect(await fills("light")).toEqual({ card: "rgb(255, 255, 255)", highlighted: "rgb(216, 236, 239)" });
  expect(await fills("dark")).toEqual({ card: "rgb(24, 35, 46)", highlighted: "rgb(22, 56, 63)" });
});
